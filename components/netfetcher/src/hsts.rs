use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use url::Url;

pub trait HstsStore: Send + Sync {
    fn is_secure(&self, host: &str) -> bool;
    fn record(&self, host: &str, max_age_secs: u64, include_subdomains: bool);
    fn forget_site(&self, domain: &str);
    fn clear(&self);
}

impl<T: HstsStore + ?Sized> HstsStore for Arc<T> {
    fn is_secure(&self, host: &str) -> bool {
        (**self).is_secure(host)
    }
    fn record(&self, host: &str, max_age_secs: u64, include_subdomains: bool) {
        (**self).record(host, max_age_secs, include_subdomains);
    }
    fn forget_site(&self, domain: &str) {
        (**self).forget_site(domain);
    }
    fn clear(&self) {
        (**self).clear();
    }
}

struct Entry {
    expiry: Option<SystemTime>,
    include_subdomains: bool,
}

#[derive(Default)]
pub struct InMemoryHsts {
    hosts: Mutex<HashMap<String, Entry>>,
}

impl InMemoryHsts {
    pub fn new() -> Self {
        Self::default()
    }
}

impl HstsStore for InMemoryHsts {
    fn is_secure(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        let now = SystemTime::now();
        let Ok(map) = self.hosts.lock() else {
            return false;
        };
        map.iter().any(|(domain, e)| {
            e.expiry.is_none_or(|at| at > now)
                && (host == *domain || (e.include_subdomains && is_subdomain(&host, domain)))
        })
    }

    fn record(&self, host: &str, max_age_secs: u64, include_subdomains: bool) {
        let host = host.to_ascii_lowercase();
        let Ok(mut map) = self.hosts.lock() else {
            return;
        };
        if max_age_secs == 0 {
            map.remove(&host);
            return;
        }
        map.insert(
            host,
            Entry {
                expiry: SystemTime::now().checked_add(Duration::from_secs(max_age_secs)),
                include_subdomains,
            },
        );
    }

    fn forget_site(&self, domain: &str) {
        let domain = domain.to_ascii_lowercase();
        if let Ok(mut hosts) = self.hosts.lock() {
            hosts.retain(|host, _| *host != domain && !is_subdomain(host, &domain));
        }
    }

    fn clear(&self) {
        if let Ok(mut hosts) = self.hosts.lock() {
            hosts.clear();
        }
    }
}

pub(crate) fn should_upgrade(url: &Url, store: &dyn HstsStore) -> bool {
    url.scheme() == "http" && url.host_str().is_some_and(|h| store.is_secure(h))
}

pub(crate) fn parse_sts(value: &str) -> Option<(u64, bool)> {
    let mut max_age = None;
    let mut include_subdomains = false;
    for directive in value.split(';') {
        let lower = directive.trim().to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("max-age=") {
            max_age = v.trim().trim_matches('"').parse::<u64>().ok();
        } else if lower == "includesubdomains" {
            include_subdomains = true;
        }
    }
    max_age.map(|ma| (ma, include_subdomains))
}

fn is_subdomain(host: &str, domain: &str) -> bool {
    host.len() > domain.len()
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sts_header() {
        assert_eq!(parse_sts("max-age=31536000"), Some((31536000, false)));
        assert_eq!(
            parse_sts("max-age=600; includeSubDomains"),
            Some((600, true))
        );
        assert_eq!(parse_sts("includeSubDomains"), None);
    }

    #[test]
    fn records_and_upgrades_known_host() {
        let hsts = InMemoryHsts::new();
        hsts.record("example.org", 3600, false);
        assert!(should_upgrade(
            &"http://example.org/x".parse().unwrap(),
            &hsts
        ));
        assert!(!should_upgrade(
            &"http://other.example/".parse().unwrap(),
            &hsts
        ));
        assert!(!should_upgrade(
            &"https://example.org/".parse().unwrap(),
            &hsts
        ));
    }

    #[test]
    fn a_forgotten_site_leaves_with_its_subdomains() {
        let hsts = InMemoryHsts::new();
        for host in ["example.org", "api.example.org", "myexample.org"] {
            hsts.record(host, 3600, false);
        }
        hsts.forget_site("Example.org");
        assert!(!hsts.is_secure("example.org"));
        assert!(!hsts.is_secure("api.example.org"));
        assert!(hsts.is_secure("myexample.org"));
    }

    #[test]
    fn include_subdomains_reaches_children_only_when_set() {
        let hsts = InMemoryHsts::new();
        hsts.record("example.org", 3600, true);
        assert!(should_upgrade(
            &"http://api.example.org/".parse().unwrap(),
            &hsts
        ));

        let narrow = InMemoryHsts::new();
        narrow.record("example.org", 3600, false);
        assert!(!should_upgrade(
            &"http://api.example.org/".parse().unwrap(),
            &narrow
        ));
    }

    #[test]
    fn an_age_past_the_end_of_the_clock_never_expires() {
        let hsts = InMemoryHsts::new();
        hsts.record("example.org", u64::MAX, false);
        assert!(hsts.is_secure("example.org"));
        hsts.record("example.org", 0, false);
        assert!(!hsts.is_secure("example.org"));
    }

    #[test]
    fn max_age_zero_clears() {
        let hsts = InMemoryHsts::new();
        hsts.record("example.org", 3600, false);
        hsts.record("example.org", 0, false);
        assert!(!should_upgrade(
            &"http://example.org/".parse().unwrap(),
            &hsts
        ));
    }
}
