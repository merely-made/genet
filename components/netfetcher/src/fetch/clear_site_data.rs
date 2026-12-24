use url::Url;

use crate::FetchContext;
use crate::cache::{CachePart, domain_of, members, site_of};

use super::exchange::Hop;
use super::mixed_content::is_loopback;

const COOKIES: &str = "\"cookies\"";
const CACHE: &str = "\"cache\"";
const EVERYTHING: &str = "\"*\"";

pub(super) fn obey(cx: &FetchContext, hop: &Hop<'_>, headers: &[(String, String)]) {
    if hop.cookies.is_none() {
        return;
    }
    if asks_for(COOKIES, hop.url, headers)
        && let Some(site) = site_of(hop.url)
    {
        cx.cookies.forget_site(domain_of(&site));
    }
    if empties_the_cache(hop.url, headers)
        && let Some(host) = hop.url.host_str()
    {
        cx.cache.forget(CachePart::host(host, hop.site));
    }
}

pub(super) fn empties_the_cache(url: &Url, headers: &[(String, String)]) -> bool {
    asks_for(CACHE, url, headers)
}

fn asks_for(kind: &str, url: &Url, headers: &[(String, String)]) -> bool {
    (url.scheme() == "https" || is_loopback(url))
        && members(headers, "clear-site-data").any(|member| member == kind || member == EVERYTHING)
}
