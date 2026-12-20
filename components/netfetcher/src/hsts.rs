use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use url::Url;

pub trait HstsStore: Send + Sync {
    fn is_secure(&self, host: &str) -> bool;
    fn record(&self, host: &str, max_age_secs: u64, include_subdomains: bool);
}

struct Entry {
    expiry: SystemTime,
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
            e.expiry > now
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
                expiry: SystemTime::now() + Duration::from_secs(max_age_secs),
                include_subdomains,
            },
        );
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
