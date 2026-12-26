use genet_wire::network::{Login, Proxy, ProxyKind};
use percent_encoding::percent_decode_str;
use url::Url;

#[must_use]
pub fn read_proxy(text: &str) -> Option<Proxy> {
    let (scheme, rest) = text
        .trim()
        .split_once("://")
        .unwrap_or(("http", text.trim()));
    let kind = kind_of(&scheme.to_ascii_lowercase())?;
    let url = Url::parse(&format!("http://{rest}")).ok()?;
    let host = url.host_str()?.trim_matches(['[', ']']);
    let port = port_in(rest).unwrap_or(default_port(kind));
    Some(Proxy {
        kind,
        host: host.to_owned(),
        port: (port > 0).then_some(port)?,
        login: login_in(&url),
    })
}

pub(crate) fn default_port(kind: ProxyKind) -> u16 {
    match kind {
        ProxyKind::Http => 80,
        ProxyKind::Https => 443,
        ProxyKind::Socks4 | ProxyKind::Socks5 => 1080,
    }
}

fn kind_of(scheme: &str) -> Option<ProxyKind> {
    match scheme {
        "http" => Some(ProxyKind::Http),
        "https" => Some(ProxyKind::Https),
        "socks4" | "socks4a" => Some(ProxyKind::Socks4),
        "socks" | "socks5" | "socks5h" => Some(ProxyKind::Socks5),
        _ => None,
    }
}

fn port_in(rest: &str) -> Option<u16> {
    let place = rest.split(['/', '?', '#']).next()?;
    let (_, port) = place.rsplit_once(':')?;
    port.parse().ok()
}

fn login_in(url: &Url) -> Option<Login> {
    let plain = |text| percent_decode_str(text).decode_utf8_lossy().into_owned();
    let login = Login {
        user: plain(url.username()),
        password: plain(url.password().unwrap_or_default()),
    };
    (!login.user.is_empty() || !login.password.is_empty()).then_some(login)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_is_read_the_way_people_write_it() {
        for (text, kind, host, port) in [
            ("proxy.example:3128", ProxyKind::Http, "proxy.example", 3128),
            (" proxy.example ", ProxyKind::Http, "proxy.example", 80),
            ("http://10.0.0.1:8080/", ProxyKind::Http, "10.0.0.1", 8080),
            (
                "HTTPS://proxy.example",
                ProxyKind::Https,
                "proxy.example",
                443,
            ),
            (
                "socks://proxy.example",
                ProxyKind::Socks5,
                "proxy.example",
                1080,
            ),
            (
                "socks5h://proxy.example:80",
                ProxyKind::Socks5,
                "proxy.example",
                80,
            ),
            ("socks4a://[::1]:9050", ProxyKind::Socks4, "::1", 9050),
            ("[2001:db8::1]", ProxyKind::Http, "2001:db8::1", 80),
        ] {
            let proxy = read_proxy(text).unwrap();
            assert_eq!(
                (proxy.kind, proxy.host.as_str(), proxy.port),
                (kind, host, port),
                "{text}"
            );
            assert_eq!(proxy.login, None);
        }
        for text in [
            "",
            "http://",
            "ftp://proxy.example",
            "proxy.example:0",
            "a b",
            "direct://",
        ] {
            assert_eq!(read_proxy(text), None, "{text}");
        }
    }

    #[test]
    fn a_login_may_hold_any_character() {
        let proxy = read_proxy("socks5://mark:p%40ss%3Aword@proxy.example:1081").unwrap();
        let expected = Login {
            user: "mark".into(),
            password: "p@ss:word".into(),
        };
        assert_eq!((proxy.login, proxy.port), (Some(expected), 1081));
    }
}
