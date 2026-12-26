use genet_wire::network::{Hop, Proxy, ProxyKind};

use crate::address::default_port;
use crate::read_proxy;

#[must_use]
pub fn read_answer(text: &str) -> Option<Vec<Hop>> {
    if text.trim().is_empty() {
        return Some(vec![Hop::Direct]);
    }
    let hops: Vec<_> = text
        .split(';')
        .filter_map(|part| hop(part.trim()))
        .collect();
    (!hops.is_empty()).then_some(hops)
}

fn hop(part: &str) -> Option<Hop> {
    let (word, place) = part.split_once(char::is_whitespace).unwrap_or((part, ""));
    let kind = match word.to_ascii_uppercase().as_str() {
        "DIRECT" => return Some(Hop::Direct),
        "PROXY" | "HTTP" => ProxyKind::Http,
        "HTTPS" => ProxyKind::Https,
        "SOCKS" | "SOCKS4" => ProxyKind::Socks4,
        "SOCKS5" => ProxyKind::Socks5,
        _ => return None,
    };
    let place = place.trim();
    let read = read_proxy(place)?;
    let names_a_port = place
        .rsplit_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    Some(Hop::Proxy(Proxy {
        kind,
        port: if names_a_port {
            read.port
        } else {
            default_port(kind)
        },
        ..read
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(kind: ProxyKind, port: u16) -> Hop {
        Hop::Proxy(Proxy {
            kind,
            host: "proxy.example".into(),
            port,
            login: None,
        })
    }

    #[test]
    fn a_script_may_name_several_ways_in_order() {
        let text = "PROXY proxy.example:8080; https proxy.example;SOCKS proxy.example ; \
                    SOCKS5 proxy.example:1081; HTTP proxy.example; NOVEL proxy.example:1; DIRECT";
        assert_eq!(
            read_answer(text).unwrap(),
            [
                proxy(ProxyKind::Http, 8080),
                proxy(ProxyKind::Https, 443),
                proxy(ProxyKind::Socks4, 1080),
                proxy(ProxyKind::Socks5, 1081),
                proxy(ProxyKind::Http, 80),
                Hop::Direct,
            ]
        );
    }

    #[test]
    fn an_empty_answer_goes_direct_and_a_muddled_one_is_refused() {
        assert_eq!(read_answer(" ").unwrap(), [Hop::Direct]);
        assert_eq!(read_answer("PROXI proxy.example:80"), None);
        assert_eq!(read_answer("PROXY"), None);
    }
}
