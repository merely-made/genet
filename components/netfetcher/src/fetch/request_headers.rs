use bytes::Bytes;
use url::Url;

use crate::cache::{self, StoredResponse};
use crate::referrer;
use crate::request::{CacheMode, Destination, Method, ReferrerPolicy, RequestMode};
use crate::{FetchContext, Request, SameSiteContext};

use super::USER_AGENT;
use super::util::header_val;

#[allow(clippy::too_many_arguments)]
pub(super) fn assemble_request_headers(
    request: &Request,
    cx: &FetchContext,
    current_url: &Url,
    base_headers: &[(String, String)],
    method: &Method,
    body: Option<&Bytes>,
    mode: CacheMode,
    cookie_context: Option<SameSiteContext>,
    first_hop: bool,
    revalidate: &Option<StoredResponse>,
    origin_tainted: bool,
    referrer: &mut Option<Url>,
    referrer_policy: ReferrerPolicy,
) -> Vec<(String, String)> {
    let mut req_headers = base_headers.to_vec();
    if let Some(context) = cookie_context {
        let cookies = cx.cookies.cookies_for(current_url, context);
        if !cookies.is_empty() {
            req_headers.push(("cookie".to_owned(), cookies.join("; ")));
        }
    }
    if first_hop {
        if let Some(entry) = revalidate {
            req_headers.extend(cache::conditional_headers(entry));
        }
        match mode {
            CacheMode::NoCache => {
                if header_val(&req_headers, "cache-control").is_none() {
                    req_headers.push(("cache-control".to_owned(), "max-age=0".to_owned()));
                }
            },
            CacheMode::NoStore | CacheMode::Reload => {
                if header_val(&req_headers, "pragma").is_none() {
                    req_headers.push(("pragma".to_owned(), "no-cache".to_owned()));
                }
                if header_val(&req_headers, "cache-control").is_none() {
                    req_headers.push(("cache-control".to_owned(), "no-cache".to_owned()));
                }
            },
            _ => {},
        }
    }

    if header_val(&req_headers, "range").is_some() {
        req_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("accept-encoding"));
        req_headers.push(("accept-encoding".to_owned(), "identity".to_owned()));
    }

    if let Some(origin) = request.origin.as_ref() {
        let cur_cross = origin_tainted || *origin != current_url.origin();
        let iframe_navigation =
            request.mode == RequestMode::Navigate && request.destination == Destination::Iframe;
        let send_origin =
            !matches!(method, Method::Get | Method::Head) || (cur_cross && !iframe_navigation);
        if send_origin && header_val(&req_headers, "origin").is_none() {
            let value = if origin_tainted {
                "null".to_owned()
            } else {
                origin.ascii_serialization()
            };
            req_headers.push(("origin".to_owned(), value));
        }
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
