use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::Instant;

use url::{Host, Url};

use crate::WireError;

#[cfg(feature = "http")]
mod hops;
#[cfg(all(test, feature = "websocket", not(target_arch = "wasm32")))]
mod tests;

pub type Finding<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait ProxyFinder: Send + Sync {
    fn hops<'a>(&'a self, url: &'a Url) -> Finding<'a, Result<Vec<Hop>, WireError>>;
}

pub trait NameFinder: Send + Sync {
    fn addresses<'a>(&'a self, host: &'a str) -> Finding<'a, Result<Vec<IpAddr>, WireError>>;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Hop {
    Direct,
    Proxy(Proxy),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub login: Option<Login>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProxyKind {
    Http,
    Https,
    Socks4,
    Socks5,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Login {
    pub user: String,
    pub password: String,
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Login")
    }
}

impl fmt::Display for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.host.contains(':') {
            true => write!(f, "[{}]:{}", self.host, self.port),
            false => write!(f, "{}:{}", self.host, self.port),
        }
    }
}

#[derive(Clone, Default)]
pub struct NetworkChoice {
    pub proxies: Option<Arc<dyn ProxyFinder>>,
    pub names: Option<Arc<dyn NameFinder>>,
    pub offline: bool,
}

#[derive(Default)]
pub struct Network {
    now: RwLock<Current>,
    silent: Mutex<HashMap<Proxy, Instant>>,
}

#[derive(Clone, Default)]
pub(crate) struct Current {
    pub(crate) serial: u64,
    pub(crate) choice: NetworkChoice,
}

impl fmt::Debug for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let now = self.now();
        f.debug_struct("Network")
            .field("proxies", &now.choice.proxies.is_some())
            .field("names", &now.choice.names.is_some())
            .field("offline", &now.choice.offline)
            .finish()
    }
}

impl Network {
    pub fn shared() -> &'static Arc<Self> {
        static SHARED: OnceLock<Arc<Network>> = OnceLock::new();
        SHARED.get_or_init(Arc::default)
    }

    pub fn chosen(choice: NetworkChoice) -> Arc<Self> {
        let network = Self::default();
        network.choose(choice);
        Arc::new(network)
    }

    pub fn choose(&self, choice: NetworkChoice) {
        let mut now = self.now.write().unwrap_or_else(PoisonError::into_inner);
        let serial = now.serial + 1;
        *now = Current { serial, choice };
        drop(now);
        self.silent().clear();
    }

    pub fn is_offline(&self) -> bool {
        let now = self.now.read().unwrap_or_else(PoisonError::into_inner);
        now.choice.offline
    }

    pub fn reaches(&self, url: &Url) -> bool {
        !self.is_offline() || is_this_computer(url)
    }

    pub(crate) fn now(&self) -> Current {
        let now = self.now.read().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }

    fn silent(&self) -> MutexGuard<'_, HashMap<Proxy, Instant>> {
        self.silent.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn is_this_computer(url: &Url) -> bool {
    match place(url) {
        Some(Place::Name(name)) => is_local_name(name),
        Some(Place::Address(address)) => address.is_loopback(),
        None => false,
    }
}

#[cfg(feature = "http")]
fn is_link_local(url: &Url) -> bool {
    match place(url) {
        Some(Place::Address(IpAddr::V4(address))) => address.is_link_local(),
        Some(Place::Address(IpAddr::V6(address))) => address.is_unicast_link_local(),
        _ => false,
    }
}

enum Place<'a> {
    Name(&'a str),
    Address(IpAddr),
}

fn place(url: &Url) -> Option<Place<'_>> {
    Some(match url.host()? {
        Host::Domain(name) => name.parse().map_or(Place::Name(name), Place::Address),
        Host::Ipv4(address) => Place::Address(address.into()),
        Host::Ipv6(address) => Place::Address(address.into()),
    })
}

pub(crate) fn is_local_name(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    let last = name.rsplit('.').next().unwrap_or(name);
    last.eq_ignore_ascii_case("localhost")
}
