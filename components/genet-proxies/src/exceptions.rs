use std::net::IpAddr;

use url::{Host, Url};

use crate::glob;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exceptions(Vec<Rule>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    scheme: Option<String>,
    place: Place,
    port: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Everywhere,
    PlainNames,
    Like(String),
    Within(String),
    Net(IpAddr, u8),
}

impl Exceptions {
    #[must_use]
    pub fn read(text: &str) -> Self {
        Self::read_with(text, true)
    }

    #[must_use]
    pub fn read_exact(text: &str) -> Self {
        Self::read_with(text, false)
    }

    fn read_with(text: &str, with_subdomains: bool) -> Self {
        let words = text.split(|letter: char| letter.is_whitespace() || ",;|".contains(letter));
        let rules = words.filter(|word| !word.is_empty());
        Self(
            rules
                .filter_map(|word| rule(word, with_subdomains))
                .collect(),
        )
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn cover(&self, url: &Url) -> bool {
        self.0.iter().any(|rule| rule.covers(url))
    }
}

fn rule(word: &str, with_subdomains: bool) -> Option<Rule> {
    let word = word.to_ascii_lowercase();
    let (scheme, rest) = match word.split_once("://") {
        Some((scheme, rest)) => (Some(scheme.to_owned()), rest.trim_end_matches('/')),
        None => (None, word.as_str()),
    };
    let whole = |place| Rule {
        scheme: scheme.clone(),
        place,
        port: None,
    };
    match rest {
        "<local>" => return Some(whole(Place::PlainNames)),
        "*" => return Some(whole(Place::Everywhere)),
        "" => return None,
        rest if rest.starts_with('<') => return None,
        _ => {},
    }
    if let Some(net) = net(rest) {
        return Some(whole(net));
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') || host.ends_with(']') => {
            (host, Some(port.parse().ok()?))
        },
        _ => (rest, None),
    };
    if host.is_empty() || host.contains('/') {
        return None;
    }
    let place = match (net(host), host.strip_prefix('.')) {
        (Some(net), _) => net,
        (None, Some(domain)) => Place::Within(domain.to_owned()),
        (None, None) if with_subdomains && !host.contains(['*', '?']) => {
            Place::Within(host.trim_end_matches('.').to_owned())
        },
        (None, None) => Place::Like(host.trim_end_matches('.').to_owned()),
    };
    Some(Rule {
        scheme,
        place,
        port,
    })
}

fn net(text: &str) -> Option<Place> {
    let (address, bits) = match text.split_once('/') {
        Some((address, bits)) => (address, Some(bits.parse::<u8>().ok()?)),
        None => (text, None),
    };
    let address = whole_address(address.trim_matches(['[', ']']), bits.is_some())?;
    let most = if address.is_ipv4() { 32 } else { 128 };
    let bits = bits.unwrap_or(most);
    (bits <= most).then_some(Place::Net(address, bits))
}

fn whole_address(text: &str, may_be_short: bool) -> Option<IpAddr> {
    let parts = text.split('.').count();
    if may_be_short && parts < 4 && !text.contains(':') {
        return format!("{text}{}", ".0".repeat(4 - parts)).parse().ok();
    }
    text.parse().ok()
}

impl Rule {
    fn covers(&self, url: &Url) -> bool {
        self.scheme
            .as_deref()
            .is_none_or(|scheme| scheme == url.scheme())
            && self
                .port
                .is_none_or(|port| url.port_or_known_default() == Some(port))
            && url.host().is_some_and(|host| self.place.covers(&host))
    }
}

impl Place {
    fn covers(&self, host: &Host<&str>) -> bool {
        let address = match host {
            Host::Domain(_) => None,
            Host::Ipv4(address) => Some(IpAddr::V4(*address)),
            Host::Ipv6(address) => Some(IpAddr::V6(*address)),
        };
        let name = match host {
            Host::Domain(name) => name.trim_end_matches('.').to_owned(),
            Host::Ipv4(address) => address.to_string(),
            Host::Ipv6(address) => address.to_string(),
        };
        match self {
            Self::Everywhere => true,
            Self::PlainNames => address.is_none() && !name.contains('.'),
            Self::Like(pattern) => glob::matches(pattern, &name),
            Self::Within(domain) => name
                .strip_suffix(domain.as_str())
                .is_some_and(|rest| rest.is_empty() || (rest.ends_with('.') && address.is_none())),
            Self::Net(net, bits) => address.is_some_and(|address| is_within(address, *net, *bits)),
        }
    }
}

pub(crate) fn is_within(address: IpAddr, net: IpAddr, bits: u8) -> bool {
    match (address.to_canonical(), net.to_canonical()) {
        (IpAddr::V4(address), IpAddr::V4(net)) => {
            let bits = if bits > 32 {
                bits.saturating_sub(96)
            } else {
                bits
            };
            let mask = u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0);
            address.to_bits() & mask == net.to_bits() & mask
        },
        (IpAddr::V6(address), IpAddr::V6(net)) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(bits)).unwrap_or(0);
            address.to_bits() & mask == net.to_bits() & mask
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(exceptions: &Exceptions, url: &str) -> bool {
        exceptions.cover(&Url::parse(url).unwrap())
    }

    #[test]
    fn a_name_covers_the_names_below_it() {
        let exceptions =
            Exceptions::read("tree.example, .leaf.example  *.bush.example;moss.example.");
        for url in [
            "http://tree.example/",
            "https://www.tree.example:8443/",
            "http://leaf.example/",
            "http://a.b.leaf.example./",
            "http://www.bush.example/",
            "http://www.moss.example/",
        ] {
            assert!(covers(&exceptions, url), "{url}");
        }
        for url in [
            "http://bigtree.example/",
            "http://bush.example/",
            "http://example/",
        ] {
            assert!(!covers(&exceptions, url), "{url}");
        }
    }

    #[test]
    fn system_lists_name_hosts_exactly() {
        let exceptions = Exceptions::read_exact(
            "tree.example;192.168.*;<local>;<-loopback>;http://leaf.example",
        );
        for url in [
            "http://tree.example/",
            "http://192.168.4.38/",
            "http://printer/",
            "http://leaf.example/",
        ] {
            assert!(covers(&exceptions, url), "{url}");
        }
        for url in [
            "http://www.tree.example/",
            "http://192.169.0.1/",
            "https://leaf.example/",
            "http://[2001:db8::1]/",
        ] {
            assert!(!covers(&exceptions, url), "{url}");
        }
    }

    #[test]
    fn addresses_networks_and_ports_can_be_named() {
        let exceptions = Exceptions::read(
            "10.0.0.0/8 169.254/16 [2001:db8::]/32 192.0.2.7:8080 tree.example:81 fe80::1",
        );
        for url in [
            "http://169.254.7.8/",
            "http://10.200.3.4/",
            "http://[2001:db8:1::5]/",
            "http://192.0.2.7:8080/",
            "http://www.tree.example:81/",
            "http://[fe80::1]/",
        ] {
            assert!(covers(&exceptions, url), "{url}");
        }
        for url in [
            "http://11.0.0.1/",
            "http://[2001:db9::1]/",
            "http://192.0.2.7/",
            "http://tree.example/",
        ] {
            assert!(!covers(&exceptions, url), "{url}");
        }
        assert!(covers(&Exceptions::read("*"), "http://tree.example/"));
        assert!(covers(&Exceptions::read("0.0.0.0/0"), "http://192.0.2.1/"));
        assert!(Exceptions::read(" , 10.0.0.0/33 a:b").is_empty());
    }
}
