use genet_wire::network::{Proxy, ProxyKind};

use crate::{Exceptions, FixedProxies, read_proxy};

pub(super) fn read(servers: &str, exceptions: &str) -> FixedProxies {
    let mut proxies = FixedProxies {
        exceptions: Exceptions::read_exact(exceptions),
        ..FixedProxies::default()
    };
    let words = servers.split(|letter: char| letter == ';' || letter.is_whitespace());
    for word in words.filter(|word| !word.is_empty()) {
        let (scheme, place) = word.split_once('=').unwrap_or(("", word));
        let kind = match scheme.to_ascii_lowercase().as_str() {
            "socks" => ProxyKind::Socks4,
            _ => ProxyKind::Http,
        };
        let Some(proxy) = proxy(place, kind) else {
            continue;
        };
        match scheme.to_ascii_lowercase().as_str() {
            "http" => proxies.plain = Some(proxy),
            "https" => proxies.secure = Some(proxy),
            "socks" | "" => proxies.other = Some(proxy),
            _ => {},
        }
    }
    proxies
}

fn proxy(place: &str, kind: ProxyKind) -> Option<Proxy> {
    let proxy = read_proxy(place)?;
    match place.contains("://") {
        true => Some(proxy),
        false => Some(Proxy { kind, ..proxy }),
    }
}
