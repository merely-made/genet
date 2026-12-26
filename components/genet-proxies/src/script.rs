mod boa;
mod clock;
mod helpers;
mod runner;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use genet_wire::hyper::HttpTransport;
use genet_wire::network::{Finding, Hop, NameFinder, Network, NetworkChoice, ProxyFinder};
use genet_wire::{RawResponse, Transport, WireError, WireRequest, http};
use tokio::sync::Mutex;
use url::Url;

use crate::read_answer;
use runner::Runner;

const USUAL: Duration = Duration::from_secs(60 * 60);
const RETRY: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(15);
const LARGEST: usize = 1024 * 1024;
const REDIRECTS: usize = 5;

pub struct ScriptProxies(Arc<Inner>);

struct Inner {
    address: Url,
    transport: Arc<dyn Transport>,
    names: Option<Arc<dyn NameFinder>>,
    otherwise: Option<Arc<dyn ProxyFinder>>,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    text: String,
    runner: Option<Runner>,
    fault: Option<String>,
    tried: Option<Instant>,
    is_reading: bool,
}

impl ScriptProxies {
    /// # Errors
    ///
    /// When no secure connections can be made with the built-in cipher suites.
    pub fn new(
        address: Url,
        names: Option<Arc<dyn NameFinder>>,
        otherwise: Option<Arc<dyn ProxyFinder>>,
    ) -> Result<Self, String> {
        let network = Network::chosen(NetworkChoice {
            names: names.clone(),
            ..NetworkChoice::default()
        });
        let transport = HttpTransport::webpki(true).map_err(|error| error.to_string())?;
        let transport = Arc::new(transport.with_network(network));
        Ok(Self::over(address, transport, names, otherwise))
    }

    pub fn over(
        address: Url,
        transport: Arc<dyn Transport>,
        names: Option<Arc<dyn NameFinder>>,
        otherwise: Option<Arc<dyn ProxyFinder>>,
    ) -> Self {
        Self(Arc::new(Inner {
            address,
            transport,
            names,
            otherwise,
            held: Mutex::default(),
        }))
    }

    async fn ask(&self, url: &Url) -> Result<Vec<Hop>, String> {
        let runner = Inner::runner(&self.0).await?;
        let answer = runner
            .find(shown(url), url.host_str().unwrap_or_default())
            .await?;
        read_answer(&answer).ok_or_else(|| format!("its answer {answer:?} names no proxy"))
    }
}

impl ProxyFinder for ScriptProxies {
    fn hops<'a>(&'a self, url: &'a Url) -> Finding<'a, Result<Vec<Hop>, WireError>> {
        Box::pin(async move {
            match (self.ask(url).await, &self.0.otherwise) {
                (Ok(hops), _) => Ok(hops),
                (Err(_), Some(otherwise)) => otherwise.hops(url).await,
                (Err(why), None) => Err(WireError::ProxyScript(why)),
            }
        })
    }
}

fn shown(url: &Url) -> String {
    if matches!(url.scheme(), "http" | "ws") {
        let mut url = url.clone();
        url.set_fragment(None);
        let _ = url.set_username("");
        let _ = url.set_password(None);
        return url.into();
    }
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{}://{host}:{port}/", url.scheme()),
        None => format!("{}://{host}/", url.scheme()),
    }
}

impl Inner {
    async fn runner(this: &Arc<Self>) -> Result<Runner, String> {
        let mut held = this.held.lock().await;
        let rests = held.tried.is_some_and(|tried| {
            let wait = if held.fault.is_none() { USUAL } else { RETRY };
            tried.elapsed() < wait
        });
        if !rests && !held.is_reading {
            match held.runner.is_some() {
                true => {
                    held.is_reading = true;
                    let this = this.clone();
                    tokio::spawn(async move {
                        let text = this.read().await;
                        let mut held = this.held.lock().await;
                        held.is_reading = false;
                        this.take(&mut held, text).await;
                    });
                },
                false => {
                    let text = this.read().await;
                    this.take(&mut held, text).await;
                },
            }
        }
        match (&held.runner, &held.fault) {
            (Some(runner), _) => Ok(runner.clone()),
            (None, Some(fault)) => Err(fault.clone()),
            (None, None) => Err("it was never read".to_owned()),
        }
    }

    async fn take(&self, held: &mut Held, text: Result<String, String>) {
        held.tried = Some(Instant::now());
        let started = match text {
            Ok(text) if held.text == text && held.runner.as_ref().is_some_and(Runner::answers) => {
                held.fault = None;
                return;
            },
            Ok(text) => Runner::start(text.clone(), self.names.clone())
                .await
                .map(|runner| (text, runner)),
            Err(fault) => Err(fault),
        };
        match started {
            Ok((text, runner)) => {
                held.text = text;
                held.runner = Some(runner);
                held.fault = None;
            },
            Err(fault) => held.fault = Some(fault),
        }
    }

    async fn read(&self) -> Result<String, String> {
        let read = async {
            match self.address.scheme() {
                "file" => read_file(&self.address).await,
                _ => self.download().await,
            }
        };
        let bytes = tokio::time::timeout(PATIENCE, read)
            .await
            .unwrap_or_else(|_| Err(format!("{} does not answer", self.place())))?;
        Ok(text_of(bytes))
    }

    async fn download(&self) -> Result<Vec<u8>, String> {
        let mut url = self.address.clone();
        for _ in 0..=REDIRECTS {
            let request = WireRequest {
                url: url.clone(),
                method: http::Method::GET,
                headers: vec![("accept".to_owned(), "*/*".to_owned())],
                body: None,
                h3: None,
            };
            let answer = self.transport.send(request).await;
            let answer = answer.map_err(|error| format!("{}: {error}", self.place()))?;
            match (answer.status, location(&answer)) {
                (200, _) => return whole(answer).await,
                (301 | 302 | 303 | 307 | 308, Some(next)) => {
                    url = url.join(&next).map_err(|error| error.to_string())?;
                },
                (status, _) => return Err(format!("{} answers {status}", self.place())),
            }
        }
        Err(format!("{} leads round in circles", self.place()))
    }

    fn place(&self) -> &str {
        self.address.host_str().unwrap_or(self.address.path())
    }
}

fn location(answer: &RawResponse) -> Option<String> {
    let named = |(name, _): &&(String, String)| name.eq_ignore_ascii_case("location");
    answer
        .headers
        .iter()
        .find(named)
        .map(|(_, value)| value.clone())
}

async fn whole(answer: RawResponse) -> Result<Vec<u8>, String> {
    let mut body = answer.body;
    let mut read = Vec::new();
    while let Some(chunk) = body.next().await {
        read.extend_from_slice(&chunk.map_err(|error| error.to_string())?);
        if read.len() > LARGEST {
            return Err("it is longer than a megabyte".to_owned());
        }
    }
    Ok(read)
}

async fn read_file(address: &Url) -> Result<Vec<u8>, String> {
    let path = address
        .to_file_path()
        .map_err(|()| "its address names no file".to_owned())?;
    let read = tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut text = Vec::new();
        let file = std::fs::File::open(&path)?;
        file.take(LARGEST as u64 + 1).read_to_end(&mut text)?;
        Ok::<_, std::io::Error>(text)
    });
    let text = read.await.map_err(|error| error.to_string())?;
    let text = text.map_err(|error| error.to_string())?;
    match text.len() > LARGEST {
        true => Err("it is longer than a megabyte".to_owned()),
        false => Ok(text),
    }
}

fn text_of(bytes: Vec<u8>) -> String {
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|error| error.as_bytes().iter().copied().map(char::from).collect());
    text.trim_start_matches('\u{feff}').to_owned()
}
