use bytes::Bytes;
use url::Url;

use crate::referrer;
use crate::request::{Destination, Method, ReferrerPolicy, RequestMode};
use crate::{FetchContext, Request, SameSiteContext};

use super::USER_AGENT;
use super::cache_phase::mode_headers;
use super::metadata::metadata_headers;
use super::mixed_content::is_loopback;
use super::origin_header::origin_header;
use super::util::header_val;

const CODINGS: &str = "gzip, deflate, br, zstd";
const CODINGS_IN_THE_CLEAR: &str = "gzip, deflate";

#[allow(clippy::too_many_arguments)]
pub(super) fn assemble_request_headers(
    request: &Request,
    cx: &FetchContext,
    asked: &[Url],
    base_headers: &[(String, String)],
    method: &Method,
    body: Option<&Bytes>,
    cookie_context: Option<SameSiteContext>,
    wants_to_read: bool,
    origin_tainted: bool,
    referrer: &mut Option<Url>,
    referrer_policy: ReferrerPolicy,
) -> Vec<(String, String)> {
    let current_url = asked.last().unwrap_or(&request.url);
    let mut req_headers = base_headers.to_vec();
    if let Some(context) = cookie_context {
        let cookies = cx.cookies.cookies_for(current_url, context);
        if !cookies.is_empty() {
            req_headers.push(("cookie".to_owned(), cookies.join("; ")));
        }
    }
    req_headers.extend(mode_headers(request.cache, base_headers));

    if header_val(&req_headers, "range").is_some() {
        req_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("accept-encoding"));
        req_headers.push(("accept-encoding".to_owned(), "identity".to_owned()));
    } else if header_val(&req_headers, "accept-encoding").is_none() {
        let codings = if current_url.scheme() == "https" || is_loopback(current_url) {
            CODINGS
        } else {
            CODINGS_IN_THE_CLEAR
        };
        req_headers.push(("accept-encoding".to_owned(), codings.to_owned()));
    }

    if header_val(&req_headers, "accept").is_none() {
        let accepted = accepted(request.destination);
        req_headers.push(("accept".to_owned(), accepted.to_owned()));
    }

    if header_val(&req_headers, "origin").is_none() {
        let origin = origin_header(
            request,
            current_url,
            method,
            wants_to_read,
            origin_tainted,
            referrer_policy,
        );
        req_headers.extend(origin.map(|origin| ("origin".to_owned(), origin)));
    }

    if let Some(r) = referrer.as_ref() {
        let value = referrer::referrer_header(r, current_url, referrer_policy);
        *referrer = value.as_deref().and_then(|v| Url::parse(v).ok());
        if let Some(value) = value {
            if header_val(&req_headers, "referer").is_none() {
                req_headers.push(("referer".to_owned(), value));
            }
        }
    }

    req_headers.retain(|(name, _)| !name.to_ascii_lowercase().starts_with("sec-fetch-"));
    req_headers.extend(metadata_headers(request, asked));
    if request.mode == RequestMode::Navigate
        && header_val(&req_headers, "upgrade-insecure-requests").is_none()
    {
        req_headers.push(("upgrade-insecure-requests".to_owned(), "1".to_owned()));
    }

    if header_val(&req_headers, "user-agent").is_none() {
        req_headers.push(("user-agent".to_owned(), USER_AGENT.to_owned()));
    }
    if body.is_none()
        && matches!(method, Method::Post | Method::Put)
        && header_val(&req_headers, "content-length").is_none()
    {
        req_headers.push(("content-length".to_owned(), "0".to_owned()));
    }

    req_headers
}

fn accepted(destination: Destination) -> &'static str {
    match destination {
        Destination::Document | Destination::Iframe => {
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
        },
        Destination::Image => "image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5",
        Destination::Json => "application/json,*/*;q=0.5",
        Destination::Style => "text/css,*/*;q=0.1",
        Destination::Text => "text/plain,*/*;q=0.5",
        _ => "*/*",
    }
}
