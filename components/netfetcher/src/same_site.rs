use url::{Origin, Url};

use crate::cache::registrable;

pub(crate) fn shares_domain(origin: &Origin, target: &Url) -> bool {
    match (origin, target.host()) {
        (Origin::Tuple(_, asker, _), Some(host)) => registrable(asker) == registrable(&host),
        _ => false,
    }
}

pub(crate) fn is_same_site(origin: &Origin, target: &Url) -> bool {
    matches!(origin, Origin::Tuple(scheme, ..) if scheme == target.scheme())
        && shares_domain(origin, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(asker: &str, target: &str) -> (bool, bool) {
        let asker = Url::parse(asker).unwrap().origin();
        let target = Url::parse(target).unwrap();
        (
            shares_domain(&asker, &target),
            is_same_site(&asker, &target),
        )
    }

    #[test]
    fn a_site_is_a_scheme_and_a_registrable_domain() {
        for (asker, target, domain, site) in [
            (
                "https://a.example.org/",
                "https://b.example.org:8443/x",
                true,
                true,
            ),
            (
                "http://a.example.org/",
                "https://a.example.org/",
                true,
                false,
            ),
            ("https://example.org/", "https://example.com/", false, false),
            (
                "https://alice.github.io/",
                "https://bob.github.io/",
                false,
                false,
            ),
            (
                "https://example.org/",
                "https://example.org./",
                false,
                false,
            ),
            ("http://192.168.0.1/", "http://192.168.0.1:81/", true, true),
            ("http://192.168.0.1/", "http://192.168.0.2/", false, false),
            ("http://localhost:1/", "http://localhost:2/", true, true),
            ("data:,x", "https://example.org/", false, false),
        ] {
            assert_eq!(same(asker, target), (domain, site), "{asker} {target}");
        }
    }
}
