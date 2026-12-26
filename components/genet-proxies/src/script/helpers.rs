use std::cell::RefCell;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use genet_wire::network::NameFinder;
use tokio::runtime::Handle;

use crate::exceptions::is_within;

const KEPT: Duration = Duration::from_secs(60);
const MOST_KEPT: usize = 1024;

pub(super) struct Names {
    finder: Option<Arc<dyn NameFinder>>,
    runtime: Handle,
    kept: RefCell<HashMap<String, (Instant, Vec<IpAddr>)>>,
}

impl Names {
    pub(super) fn new(finder: Option<Arc<dyn NameFinder>>, runtime: Handle) -> Self {
        Self {
            finder,
            runtime,
            kept: RefCell::default(),
        }
    }

    pub(super) fn first(&self, host: &str) -> Option<Ipv4Addr> {
        self.all(host)
            .into_iter()
            .find_map(|address| match address {
                IpAddr::V4(address) => Some(address),
                IpAddr::V6(_) => None,
            })
    }

    pub(super) fn all(&self, host: &str) -> Vec<IpAddr> {
        if let Ok(address) = host.trim_matches(['[', ']']).parse() {
            return vec![address];
        }
        if let Some((since, held)) = self.kept.borrow().get(host)
            && since.elapsed() < KEPT
        {
            return held.clone();
        }
        let found = self.look_up(host);
        let mut kept = self.kept.borrow_mut();
        if kept.len() >= MOST_KEPT {
            kept.clear();
        }
        kept.insert(host.to_owned(), (Instant::now(), found.clone()));
        found
    }

    fn look_up(&self, host: &str) -> Vec<IpAddr> {
        if host.is_empty() {
            return Vec::new();
        }
        match &self.finder {
            Some(finder) => self
                .runtime
                .block_on(finder.addresses(host))
                .unwrap_or_default(),
            None => (host, 0)
                .to_socket_addrs()
                .map(|found| found.map(|address| address.ip()).collect())
                .unwrap_or_default(),
        }
    }
}

pub(super) fn is_in_domain(host: &str, domain: &str) -> bool {
    host.to_ascii_lowercase()
        .ends_with(&domain.to_ascii_lowercase())
}

pub(super) fn is_host_or_plain(host: &str, whole: &str) -> bool {
    let (host, whole) = (host.to_ascii_lowercase(), whole.to_ascii_lowercase());
    host == whole
        || whole
            .strip_prefix(host.as_str())
            .is_some_and(|rest| rest.starts_with('.'))
}

pub(super) fn is_in_net(address: Option<Ipv4Addr>, net: &str, mask: &str) -> bool {
    let read = |text: &str| text.parse::<Ipv4Addr>().ok().map(Ipv4Addr::to_bits);
    match (address, read(net), read(mask)) {
        (Some(address), Some(net), Some(mask)) => address.to_bits() & mask == net & mask,
        _ => false,
    }
}

pub(super) fn is_in_prefix(addresses: &[IpAddr], prefix: &str) -> bool {
    let Some((net, bits)) = prefix.split_once('/') else {
        return false;
    };
    let (Ok(net), Ok(bits)) = (net.parse::<IpAddr>(), bits.parse::<u8>()) else {
        return false;
    };
    let most = if net.is_ipv4() { 32 } else { 128 };
    bits <= most
        && addresses
            .iter()
            .any(|address| is_within(*address, net, bits))
}

pub(super) fn as_number(address: &str) -> f64 {
    let bits = address.parse::<Ipv4Addr>().map_or(0, Ipv4Addr::to_bits);
    f64::from(bits)
}

pub(super) fn list(addresses: &[IpAddr]) -> String {
    let texts: Vec<_> = addresses.iter().map(ToString::to_string).collect();
    texts.join(";")
}

pub(super) fn sorted(addresses: &str) -> String {
    let read = addresses
        .split(';')
        .map(|text| text.trim().parse::<IpAddr>());
    let Ok(mut addresses) = read.collect::<Result<Vec<_>, _>>() else {
        return String::new();
    };
    addresses.sort_by_key(|address| (address.is_ipv4(), *address));
    list(&addresses)
}

pub(super) fn own_address(old: bool) -> String {
    let towards = |own: &str, far: &str| {
        let socket = UdpSocket::bind((own, 0)).ok()?;
        socket.connect((far, 53)).ok()?;
        socket
            .local_addr()
            .ok()
            .map(|address: SocketAddr| address.ip())
    };
    let v4 = towards("0.0.0.0", "192.0.2.1");
    match old {
        true => v4.unwrap_or(Ipv4Addr::LOCALHOST.into()).to_string(),
        false => {
            let v6 = towards("::", "2001:db8::1");
            let own: Vec<_> = [v6, v4].into_iter().flatten().collect();
            list(&own)
        },
    }
}
