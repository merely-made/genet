use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

pub trait AltSvcStore: Send + Sync {
    fn h3_port(&self, host: &str) -> Option<u16>;
    fn record_h3(&self, host: &str, port: u16, max_age_secs: u64);
    fn clear(&self, host: &str);
}

#[derive(Default)]
pub struct InMemoryAltSvc {
    entries: Mutex<HashMap<String, (u16, Option<SystemTime>)>>,
}

impl InMemoryAltSvc {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AltSvcStore for InMemoryAltSvc {
    fn h3_port(&self, host: &str) -> Option<u16> {
        let entries = self.entries.lock().ok()?;
        let (port, expiry) = entries.get(&host.to_ascii_lowercase())?;
        expiry
            .is_none_or(|at| at > SystemTime::now())
            .then_some(*port)
    }
    fn record_h3(&self, host: &str, port: u16, max_age_secs: u64) {
        if max_age_secs == 0 {
            self.clear(host);
            return;
        }
        if let Ok(mut entries) = self.entries.lock() {
            let expiry = SystemTime::now().checked_add(Duration::from_secs(max_age_secs));
            entries.insert(host.to_ascii_lowercase(), (port, expiry));
        }
    }
    fn clear(&self, host: &str) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(&host.to_ascii_lowercase());
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AltSvc {
    Clear,
    H3 { port: u16, max_age: u64 },
    None,
}

pub(crate) fn parse_alt_svc(value: &str) -> AltSvc {
    let value = value.trim();
    if value.eq_ignore_ascii_case("clear") {
        return AltSvc::Clear;
    }
    for alternative in value.split(',') {
        let mut params = alternative.trim().split(';');
        let Some(first) = params.next() else { continue };
        let Some((proto, authority)) = first.trim().split_once('=') else {
            continue;
        };
        if proto.trim() != "h3" {
            continue;
        }
        let authority = authority.trim().trim_matches('"');
        let Some(port) = authority
            .rsplit(':')
            .next()
            .and_then(|p| p.parse::<u16>().ok())
        else {
            continue;
        };
        let mut max_age = 86400;
        for param in params {
            if let Some(ma) = param.trim().strip_prefix("ma=") {
                if let Ok(n) = ma.trim().parse() {
                    max_age = n;
                }
            }
        }
        return AltSvc::H3 { port, max_age };
    }
    AltSvc::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_h3_advertisement() {
        assert_eq!(
            parse_alt_svc("h3=\":443\"; ma=3600"),
            AltSvc::H3 {
                port: 443,
                max_age: 3600
            }
        );
        assert_eq!(
            parse_alt_svc("h3=\"alt.example:8443\""),
            AltSvc::H3 {
                port: 8443,
                max_age: 86400
            }
        );
        assert_eq!(
            parse_alt_svc("h2=\":443\", h3=\":443\"; ma=60"),
            AltSvc::H3 {
                port: 443,
                max_age: 60
            }
        );
        assert_eq!(parse_alt_svc("clear"), AltSvc::Clear);
        assert_eq!(parse_alt_svc("h2=\":443\""), AltSvc::None);
    }

    #[test]
    fn store_records_and_expires() {
        let store = InMemoryAltSvc::new();
        store.record_h3("example.org", 443, 3600);
        assert_eq!(store.h3_port("example.org"), Some(443));
        assert_eq!(store.h3_port("EXAMPLE.ORG"), Some(443));
        assert_eq!(store.h3_port("other.example"), None);

        store.record_h3("example.org", 443, 0);
        assert_eq!(store.h3_port("example.org"), None);
    }

    #[test]
    fn an_age_past_the_end_of_the_clock_never_expires() {
        let store = InMemoryAltSvc::new();
        store.record_h3("example.org", 443, u64::MAX);
        assert_eq!(store.h3_port("example.org"), Some(443));
        store.clear("example.org");
        assert_eq!(store.h3_port("example.org"), None);
    }
}
