use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use hickory_proto::ProtoError;
use hickory_proto::op::{Edns, Message, MessageType, OpCode, Query, ResponseCode};
use hickory_proto::rr::rdata::opt::{ClientSubnet, EdnsOption};
use hickory_proto::rr::{Name, RData, RecordType};
use url::Url;

use crate::hyper::HttpTransport;
use crate::network::{Finding, NameFinder, Network, NetworkChoice, ProxyFinder};
use crate::{RawResponse, Transport, WireError, WireRequest, dial};

const MESSAGE: &str = "application/dns-message";
const LONGEST: u32 = 24 * 60 * 60;
const SHORTEST: u32 = 10;
const UNKNOWN: u32 = 30;
const MOST_BYTES: usize = 64 * 1024;
const MOST_HELD: usize = 4096;
const PADDING: u16 = 12;
const PADDED_TO: usize = 128;
const OPTION_HEAD: usize = 4;
const PATIENCE: Duration = Duration::from_secs(10);
const PATIENCE_WITH_SYSTEM: Duration = Duration::from_secs(2);
const SERVICE_REST: Duration = Duration::from_secs(60);

type Slot = Arc<tokio::sync::Mutex<Option<Held>>>;

pub struct PrivateNames {
    service: Url,
    transport: Arc<dyn Transport>,
    or_system: bool,
    held: Mutex<HashMap<String, Slot>>,
    silent_since: Mutex<Option<Instant>>,
}

struct Held {
    found: Vec<IpAddr>,
    until: Instant,
}

#[derive(Default)]
struct Answer {
    found: Vec<IpAddr>,
    lasts: Option<u32>,
}

impl PrivateNames {
    pub fn new(service: Url, transport: Arc<dyn Transport>, or_system: bool) -> Self {
        Self {
            service,
            transport,
            or_system,
            held: Mutex::default(),
            silent_since: Mutex::default(),
        }
    }

    /// # Errors
    ///
    /// When no secure connections can be made with the built-in cipher suites.
    pub fn over(
        service: Url,
        proxies: Option<Arc<dyn ProxyFinder>>,
        or_system: bool,
    ) -> Result<Self, rustls::Error> {
        let network = Network::chosen(NetworkChoice {
            proxies,
            ..NetworkChoice::default()
        });
        let patience = match or_system {
            true => PATIENCE_WITH_SYSTEM,
            false => PATIENCE,
        };
        let transport = HttpTransport::webpki(true)?
            .with_network(network)
            .with_response_timeout(patience);
        Ok(Self::new(service, Arc::new(transport), or_system))
    }

    async fn find(&self, host: &str) -> Result<Vec<IpAddr>, WireError> {
        let slot = self.slot(host);
        let mut held = slot.lock().await;
        if let Some(held) = held.as_ref().filter(|held| held.until > Instant::now()) {
            return Ok(held.found.clone());
        }
        let answer = self.ask(host).await?;
        let lasts = answer.lasts.unwrap_or(UNKNOWN).clamp(SHORTEST, LONGEST);
        *held = Some(Held {
            found: answer.found.clone(),
            until: Instant::now() + Duration::from_secs(lasts.into()),
        });
        Ok(answer.found)
    }

    fn slot(&self, host: &str) -> Slot {
        let mut held = lock(&self.held);
        if held.len() >= MOST_HELD {
            let now = Instant::now();
            held.retain(|_, slot| match slot.try_lock() {
                Ok(held) => held.as_ref().is_some_and(|held| held.until > now),
                Err(_) => true,
            });
        }
        held.entry(host.to_ascii_lowercase()).or_default().clone()
    }

    async fn ask(&self, host: &str) -> Result<Answer, WireError> {
        let name = Name::from_ascii(format!("{}.", host.trim_end_matches('.')))
            .map_err(|_| WireError::NoAddress(host.to_owned()))?;
        let answers = tokio::join!(
            self.ask_for(&name, RecordType::AAAA),
            self.ask_for(&name, RecordType::A)
        );
        let (mut answer, other) = match answers {
            (Err(error), Err(_)) => return Err(error),
            (six, four) => (six.unwrap_or_default(), four.unwrap_or_default()),
        };
        answer.found.extend(other.found);
        answer.lasts = answer.lasts.into_iter().chain(other.lasts).min();
        Ok(answer)
    }

    async fn ask_for(&self, name: &Name, kind: RecordType) -> Result<Answer, WireError> {
        let silent = || WireError::NamesSilent(self.service.host_str().unwrap_or_default().into());
        let question = question(name, kind).map_err(|_| silent())?;
        let request = WireRequest {
            url: self.service.clone(),
            method: http::Method::POST,
            headers: vec![
                ("accept".to_owned(), MESSAGE.to_owned()),
                ("content-type".to_owned(), MESSAGE.to_owned()),
            ],
            body: Some(question.into()),
            h3: None,
        };
        let response = self
            .transport
            .send(request)
            .await
            .map_err(|error| match error {
                WireError::Offline => WireError::Offline,
                _ => silent(),
            })?;
        read(response).await.ok_or_else(silent)
    }

    fn is_silent(&self) -> bool {
        lock(&self.silent_since).is_some_and(|since| since.elapsed() < SERVICE_REST)
    }

    async fn or_system(&self, host: &str) -> Result<Vec<IpAddr>, WireError> {
        if !self.is_silent() {
            let found = self.find(host).await;
            *lock(&self.silent_since) = found.is_err().then(Instant::now);
            if let Ok(found) = found
                && !found.is_empty()
            {
                return Ok(found);
            }
        }
        Ok(dial::ask_system(host).await.unwrap_or_default())
    }
}

impl NameFinder for PrivateNames {
    fn addresses<'a>(&'a self, host: &'a str) -> Finding<'a, Result<Vec<IpAddr>, WireError>> {
        Box::pin(async move {
            if is_of_this_network(host) {
                Ok(dial::ask_system(host).await.unwrap_or_default())
            } else if self.or_system {
                self.or_system(host).await
            } else {
                self.find(host).await
            }
        })
    }
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_of_this_network(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    !host.contains('.')
        || ["local", "internal", "home.arpa"]
            .into_iter()
            .any(|domain| {
                host.strip_suffix(domain)
                    .is_some_and(|rest| rest.ends_with('.'))
            })
}

fn question(name: &Name, kind: RecordType) -> Result<Vec<u8>, ProtoError> {
    let mut message = Message::new(0, MessageType::Query, OpCode::Query);
    message.metadata.recursion_desired = true;
    message.add_query(Query::query(name.clone(), kind));
    let mut edns = Edns::new();
    let nobody = ClientSubnet::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0, 0);
    edns.options_mut().insert(EdnsOption::Subnet(nobody));
    message.set_edns(edns.clone());
    let length = message.to_vec()?.len() + OPTION_HEAD;
    let padding = vec![0; length.next_multiple_of(PADDED_TO) - length];
    edns.options_mut()
        .insert(EdnsOption::Unknown(PADDING, padding));
    message.set_edns(edns);
    message.to_vec()
}

async fn read(response: RawResponse) -> Option<Answer> {
    let header = |wanted: &str| {
        let mut headers = response.headers.iter();
        headers.find_map(|(name, value)| name.eq_ignore_ascii_case(wanted).then_some(value.trim()))
    };
    let is_message = header("content-type").is_some_and(|kind| {
        let kind = kind.split(';').next().unwrap_or_default();
        kind.trim().eq_ignore_ascii_case(MESSAGE)
    });
    if response.status != 200 || !is_message {
        return None;
    }
    let age = header("age").and_then(|age| age.parse().ok()).unwrap_or(0);
    let mut body = response.body;
    let mut bytes = BytesMut::new();
    while let Some(chunk) = body.next().await {
        bytes.extend_from_slice(&chunk.ok()?);
        if bytes.len() > MOST_BYTES {
            return None;
        }
    }
    understand(&bytes.freeze(), age)
}

fn understand(bytes: &Bytes, age: u32) -> Option<Answer> {
    let message = Message::from_vec(bytes).ok()?;
    let answered = matches!(
        message.metadata.response_code,
        ResponseCode::NoError | ResponseCode::NXDomain
    );
    if !answered || message.metadata.message_type != MessageType::Response {
        return None;
    }
    let found: Vec<IpAddr> = message
        .answers
        .iter()
        .filter_map(|record| match &record.data {
            RData::A(address) => Some(IpAddr::V4(address.0)),
            RData::AAAA(address) => Some(IpAddr::V6(address.0)),
            _ => None,
        })
        .collect();
    let lasts = message.answers.iter().map(|record| record.ttl).min();
    Some(Answer {
        lasts: lasts
            .filter(|_| !found.is_empty())
            .map(|ttl| ttl.saturating_sub(age)),
        found,
    })
}

#[cfg(test)]
mod tests;
