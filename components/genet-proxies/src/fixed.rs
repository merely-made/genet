use genet_wire::WireError;
use genet_wire::network::{Finding, Hop, Proxy, ProxyFinder};
use url::Url;

use crate::Exceptions;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixedProxies {
    pub plain: Option<Proxy>,
    pub secure: Option<Proxy>,
    pub other: Option<Proxy>,
    pub exceptions: Exceptions,
}

impl FixedProxies {
    #[must_use]
    pub fn for_all(proxy: Proxy, exceptions: Exceptions) -> Self {
        Self {
            other: Some(proxy),
            exceptions,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.plain.is_none() && self.secure.is_none() && self.other.is_none()
    }

    #[must_use]
    pub fn hop(&self, url: &Url) -> Hop {
        if self.exceptions.cover(url) {
            return Hop::Direct;
        }
        let proxy = match url.scheme() {
            "http" => self.plain.as_ref().or(self.other.as_ref()),
            "https" => self.secure.as_ref().or(self.other.as_ref()),
            _ => self
                .other
                .as_ref()
                .or(self.secure.as_ref())
                .or(self.plain.as_ref()),
        };
        proxy.cloned().map_or(Hop::Direct, Hop::Proxy)
    }
}

impl ProxyFinder for FixedProxies {
    fn hops<'a>(&'a self, url: &'a Url) -> Finding<'a, Result<Vec<Hop>, WireError>> {
        Box::pin(async { Ok(vec![self.hop(url)]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_proxy;

    fn used(proxies: &FixedProxies, url: &str) -> String {
        match proxies.hop(&Url::parse(url).unwrap()) {
            Hop::Direct => "direct".to_owned(),
            Hop::Proxy(proxy) => proxy.to_string(),
        }
    }

    #[test]
    fn each_kind_of_address_has_its_proxy() {
        let proxies = FixedProxies {
            plain: read_proxy("plain:1"),
            secure: read_proxy("secure:2"),
            other: read_proxy("socks://other:3"),
            exceptions: Exceptions::read("near.example"),
        };
        assert_eq!(used(&proxies, "http://tree.example/"), "plain:1");
        assert_eq!(used(&proxies, "https://tree.example/"), "secure:2");
        assert_eq!(used(&proxies, "wss://tree.example/"), "other:3");
        assert_eq!(used(&proxies, "https://www.near.example/"), "direct");
        let some = FixedProxies {
            other: None,
            ..proxies
        };
        assert_eq!(used(&some, "ws://tree.example/"), "secure:2");
        let one = FixedProxies {
            secure: None,
            ..some
        };
        assert_eq!(used(&one, "https://tree.example/"), "direct");
        assert_eq!(used(&one, "ws://tree.example/"), "plain:1");
        assert!(FixedProxies::default().is_empty() && !one.is_empty());
    }
}
