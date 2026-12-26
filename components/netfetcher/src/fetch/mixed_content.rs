use url::Url;

use crate::hsts;
use crate::{Destination, FetchContext};

pub(super) fn resolve_mixed_content(
    url: &mut Url,
    destination: Destination,
    secure_context: bool,
    upgrade_insecure: bool,
    cx: &FetchContext,
) -> bool {
    if url.scheme() != "http" {
        return false;
    }
    if hsts::should_upgrade(url, cx.hsts.as_ref()) {
        let _ = url.set_scheme("https");
        return false;
    }
    if upgrade_insecure && !is_loopback(url) {
        let _ = url.set_scheme("https");
        return false;
    }
    if !secure_context || is_loopback(url) {
        return false;
    }
    let is_upgradeable = matches!(
        destination,
        Destination::Image | Destination::Audio | Destination::Video
    );
    if is_upgradeable {
        let _ = url.set_scheme("https");
    }
    !is_upgradeable
}

pub(super) fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => {
            let domain = domain.to_ascii_lowercase();
            domain == "localhost" || domain.ends_with(".localhost")
        },
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}
