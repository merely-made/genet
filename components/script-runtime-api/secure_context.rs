use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SecureContext(pub(crate) bool);

impl Default for SecureContext {
    fn default() -> Self {
        Self(true)
    }
}

pub(crate) fn potentially_trustworthy(url: &str) -> Option<bool> {
    let url = url::Url::parse(url).ok()?;
    match url.scheme() {
        "about" | "data" => None,
        "https" | "wss" | "file" => Some(true),
        "blob" => potentially_trustworthy(url.path()),
        _ => Some(match url.host() {
            Some(url::Host::Domain(name)) => {
                let name = name.to_ascii_lowercase();
                name == "localhost" || name.ends_with(".localhost")
            },
            Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
            Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
            None => false,
        }),
    }
}

pub(crate) fn for_document(url: &str, parent: Option<SecureContext>, creator: SecureContext) -> SecureContext {
    match potentially_trustworthy(url) {
        Some(trusted) => SecureContext(trusted && parent.is_none_or(|parent| parent.0)),
        None => creator,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trustworthy_urls_follow_secure_contexts() {
        for (url, expected) in [
            ("https://example.test/", Some(true)),
            ("wss://example.test/", Some(true)),
            ("file:///tmp/page.html", Some(true)),
            ("http://localhost:8000/", Some(true)),
            ("http://app.localhost/", Some(true)),
            ("http://127.0.0.1/", Some(true)),
            ("http://[::1]/", Some(true)),
            ("http://web-platform.test/", Some(false)),
            ("ws://example.test/", Some(false)),
            ("blob:https://example.test/0d5a", Some(true)),
            ("blob:http://example.test/0d5a", Some(false)),
            ("about:blank", None),
            ("about:srcdoc", None),
            ("data:text/html,hi", None),
            ("not a url", None),
        ] {
            assert_eq!(potentially_trustworthy(url), expected, "{url}");
        }
    }

    #[test]
    fn nested_documents_need_a_secure_parent() {
        let (secure, insecure) = (SecureContext(true), SecureContext(false));
        assert_eq!(for_document("https://a.test/", None, insecure), secure, "top level: the URL decides");
        assert_eq!(for_document("https://a.test/", Some(insecure), secure), insecure);
        assert_eq!(for_document("https://a.test/", Some(secure), insecure), secure);
        assert_eq!(for_document("http://a.test/", Some(secure), secure), insecure);
        assert_eq!(for_document("about:blank", Some(secure), insecure), insecure, "about:blank inherits its creator");
    }
}
