use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::cache::{domain_of, lines, registrable_domain};
use crate::transport::H3Route;

mod saved;

pub use saved::SavedAltSvc;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct H3Offer {
    pub host: Option<String>,
    pub port: u16,
    pub until: SystemTime,
    pub persist: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Offerer {
    pub site: String,
    pub origin: String,
}

impl Offerer {
    fn is_of(&self, domain: &str) -> bool {
        let offering = Url::parse(&self.origin).ok();
        let offering = offering.as_ref().and_then(registrable_domain);
        domain_of(&self.site).eq_ignore_ascii_case(domain)
            || offering.is_some_and(|offering| offering.eq_ignore_ascii_case(domain))
    }
}

pub trait AltSvcStore: Send + Sync {
    fn offer(&self, by: &Offerer) -> Option<H3Offer>;
    fn record(&self, by: Offerer, offer: H3Offer);
    fn withdraw(&self, by: &Offerer);
    fn network_changed(&self);
    fn forget_site(&self, domain: &str);
    fn clear(&self);

    fn route(&self, site: &str, url: &Url) -> Option<H3Route> {
        if url.scheme() != "https" {
            return None;
        }
        let offer = self.offer(&offerer(site, url))?;
        Some(H3Route {
            host: offer.host.or_else(|| url.host_str().map(str::to_owned))?,
            port: offer.port,
        })
    }
}

impl<T: AltSvcStore + ?Sized> AltSvcStore for Arc<T> {
    fn offer(&self, by: &Offerer) -> Option<H3Offer> {
        (**self).offer(by)
    }
    fn record(&self, by: Offerer, offer: H3Offer) {
        (**self).record(by, offer);
    }
    fn withdraw(&self, by: &Offerer) {
        (**self).withdraw(by);
    }
    fn network_changed(&self) {
        (**self).network_changed();
    }
    fn forget_site(&self, domain: &str) {
        (**self).forget_site(domain);
    }
    fn clear(&self) {
        (**self).clear();
    }
}

#[derive(Default)]
pub struct InMemoryAltSvc {
    offers: Mutex<HashMap<Offerer, H3Offer>>,
}

impl InMemoryAltSvc {
    pub fn new() -> Self {
        Self::default()
    }

    fn change(&self, edit: impl FnOnce(&mut HashMap<Offerer, H3Offer>)) {
        if let Ok(mut offers) = self.offers.lock() {
            edit(&mut offers);
        }
    }
}

impl AltSvcStore for InMemoryAltSvc {
    fn offer(&self, by: &Offerer) -> Option<H3Offer> {
        let offers = self.offers.lock().ok()?;
        offers
            .get(by)
            .filter(|offer| offer.until > SystemTime::now())
            .cloned()
    }
    fn record(&self, by: Offerer, offer: H3Offer) {
        self.change(|offers| {
            offers.insert(by, offer);
        });
    }
    fn withdraw(&self, by: &Offerer) {
        self.change(|offers| {
            offers.remove(by);
        });
    }
    fn network_changed(&self) {
        self.change(|offers| offers.retain(|_, offer| offer.persist));
    }
    fn forget_site(&self, domain: &str) {
        self.change(|offers| offers.retain(|by, _| !by.is_of(domain)));
    }
    fn clear(&self) {
        self.change(HashMap::clear);
    }
}

fn offerer(site: &str, url: &Url) -> Offerer {
    Offerer {
        site: site.to_owned(),
        origin: url.origin().ascii_serialization(),
    }
}

pub(crate) fn note_offers(
    store: &dyn AltSvcStore,
    site: &str,
    url: &Url,
    headers: &[(String, String)],
) {
    if lines(headers, "alt-svc").next().is_none() {
        return;
    }
    let stated = lines(headers, "alt-svc")
        .find_map(|line| parse_alt_svc(line, SystemTime::now(), lines(headers, "age").next()));
    match stated {
        Some(offer) => store.record(offerer(site, url), offer),
        None => store.withdraw(&offerer(site, url)),
    }
}

fn parse_alt_svc(value: &str, now: SystemTime, age: Option<&str>) -> Option<H3Offer> {
    value.split(',').find_map(|alternative| {
        let mut parts = alternative.split(';').map(str::trim);
        let (protocol, authority) = parts.next()?.split_once('=')?;
        if protocol.trim() != "h3" {
            return None;
        }
        let (host, port) = authority.trim().trim_matches('"').rsplit_once(':')?;
        let port = port.parse().ok().filter(|port| *port != 0)?;
        let mut lasts = DAY;
        let mut persist = false;
        for part in parts {
            match part.split_once('=') {
                Some(("ma", seconds)) => {
                    let seconds = seconds.trim_matches('"').parse();
                    lasts = seconds.map_or(DAY, Duration::from_secs);
                },
                Some(("persist", flag)) => persist = flag.trim_matches('"') == "1",
                _ => {},
            }
        }
        let held = age
            .and_then(|age| age.trim().parse().ok())
            .map_or(Duration::ZERO, Duration::from_secs);
        let left = lasts.checked_sub(held).filter(|left| !left.is_zero())?;
        Some(H3Offer {
            host: (!host.is_empty()).then(|| host.to_ascii_lowercase()),
            port,
            until: now.checked_add(left).unwrap_or(now + DAY * 365),
            persist,
        })
    })
}

#[cfg(test)]
#[path = "altsvc/tests.rs"]
mod tests;
