use std::time::Duration;

use super::*;

const PROXY_REST: Duration = Duration::from_secs(5 * 60);

impl Network {
    pub(crate) async fn hops(&self, now: &Current, url: &Url) -> Result<Vec<Hop>, WireError> {
        if is_this_computer(url) {
            return Ok(vec![Hop::Direct]);
        }
        if now.choice.offline {
            return Err(WireError::Offline);
        }
        if is_link_local(url) {
            return Ok(vec![Hop::Direct]);
        }
        let hops = match &now.choice.proxies {
            Some(proxies) => proxies.hops(url).await?,
            None => Vec::new(),
        };
        Ok(match hops.is_empty() {
            true => vec![Hop::Direct],
            false => self.silent_last(hops),
        })
    }

    pub(crate) fn note(&self, hop: &Hop, answers: bool) {
        let Hop::Proxy(proxy) = hop else { return };
        match answers {
            true => self.silent().remove(proxy),
            false => self.silent().insert(proxy.clone(), Instant::now()),
        };
    }

    pub(super) fn silent_last(&self, mut hops: Vec<Hop>) -> Vec<Hop> {
        if hops.len() > 1 {
            let mut silent = self.silent();
            silent.retain(|_, since| since.elapsed() < PROXY_REST);
            hops.sort_by_key(|hop| matches!(hop, Hop::Proxy(proxy) if silent.contains_key(proxy)));
        }
        hops
    }
}
