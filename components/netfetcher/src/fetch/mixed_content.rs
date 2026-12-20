use url::Url;

use crate::FetchContext;
use crate::hsts;

pub(super) fn resolve_mixed_content(
    url: &mut Url,
    destination: crate::Destination,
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
    if !secure_context {
        return false;
    }
    if destination.is_optionally_blockable() {
        let _ = url.set_scheme("https");
        false
    } else {
        true
    }
}

fn is_loopback(url: &Url) -> bool {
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

pub(super) fn is_same_site(origin: Option<&url::Origin>, target: &Url) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    match (origin_host(origin), target.host_str()) {
        (Some(oh), Some(th)) => same_registrable_domain(&oh, th),
        _ => false,
    }
}

pub(super) fn is_iframe_same_site(origin: Option<&url::Origin>, target: &Url) -> bool {
    matches!(origin, Some(url::Origin::Tuple(scheme, _, _)) if scheme == target.scheme())
        && is_same_site(origin, target)
}

fn origin_host(origin: &url::Origin) -> Option<String> {
    match origin {
        url::Origin::Tuple(_, host, _) => Some(host.to_string()),
        url::Origin::Opaque(_) => None,
    }
}

fn same_registrable_domain(a: &str, b: &str) -> bool {
    match (psl::domain_str(a), psl::domain_str(b)) {
        (Some(da), Some(db)) => da.eq_ignore_ascii_case(db),
        _ => a.eq_ignore_ascii_case(b),
    }
}
