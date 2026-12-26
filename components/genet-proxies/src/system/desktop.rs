use std::collections::HashMap;
use std::time::{Duration, Instant};

use genet_wire::WireError;
use genet_wire::network::{Finding, Hop, ProxyFinder};
use tokio::sync::Mutex;
use url::Url;
use zbus::Connection;

use crate::read_proxy;

const KEPT: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(3);
const MOST_KEPT: usize = 1024;

#[derive(Default)]
pub(super) struct DesktopProxies(Mutex<State>);

#[derive(Default)]
struct State {
    bus: Option<Connection>,
    silent: Option<Instant>,
    kept: HashMap<String, (Instant, Vec<Hop>)>,
}

impl ProxyFinder for DesktopProxies {
    fn hops<'a>(&'a self, url: &'a Url) -> Finding<'a, Result<Vec<Hop>, WireError>> {
        Box::pin(async move { Ok(self.ask(asked(url)).await.unwrap_or(vec![Hop::Direct])) })
    }
}

fn asked(url: &Url) -> String {
    let scheme = match url.scheme() {
        "https" | "wss" => "https",
        _ => "http",
    };
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{scheme}://{host}:{port}/"),
        None => format!("{scheme}://{host}/"),
    }
}

impl DesktopProxies {
    async fn ask(&self, address: String) -> Option<Vec<Hop>> {
        let state = self.0.lock().await;
        if let Some((since, hops)) = state.kept.get(&address)
            && since.elapsed() < KEPT
        {
            return Some(hops.clone());
        }
        if state.silent.is_some_and(|since| since.elapsed() < RETRY) {
            return None;
        }
        let bus = state.bus.clone();
        drop(state);
        let answer = tokio::time::timeout(PATIENCE, look_up(bus, &address)).await;
        let mut state = self.0.lock().await;
        let hops = match answer {
            Ok(Ok((bus, hops))) => {
                state.bus = Some(bus);
                hops
            },
            Ok(Err(error)) if is_about_the_address(&error) => vec![Hop::Direct],
            _ => {
                state.silent = Some(Instant::now());
                state.bus = None;
                return None;
            },
        };
        state.silent = None;
        if state.kept.len() >= MOST_KEPT {
            state.kept.clear();
        }
        state.kept.insert(address, (Instant::now(), hops.clone()));
        Some(hops)
    }
}

async fn look_up(bus: Option<Connection>, address: &str) -> zbus::Result<(Connection, Vec<Hop>)> {
    let bus = match bus {
        Some(bus) => bus,
        None => Connection::session().await?,
    };
    let answer = bus
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.ProxyResolver"),
            "Lookup",
            &(address,),
        )
        .await?;
    let named: Vec<String> = answer.body().deserialize()?;
    let hops: Vec<_> = named.iter().filter_map(|text| hop(text)).collect();
    Ok((
        bus,
        if hops.is_empty() {
            vec![Hop::Direct]
        } else {
            hops
        },
    ))
}

fn is_about_the_address(error: &zbus::Error) -> bool {
    let zbus::Error::MethodError(name, ..) = error else {
        return false;
    };
    let general = name.as_str().strip_prefix("org.freedesktop.DBus.Error.");
    general.is_none_or(|name| matches!(name, "Failed" | "InvalidArgs"))
}

fn hop(text: &str) -> Option<Hop> {
    match text.starts_with("direct:") {
        true => Some(Hop::Direct),
        false => read_proxy(text).map(Hop::Proxy),
    }
}
