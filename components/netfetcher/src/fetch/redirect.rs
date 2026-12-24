use bytes::Bytes;
use url::Url;

use crate::cors;
use crate::referrer;
use crate::request::{Method, RedirectMode, ReferrerPolicy, RequestMode};
use crate::response::{ResponseBody, ResponseType};
use crate::{FetchContext, Request, Response};

use super::mixed_content::resolve_mixed_content;
use super::util::header_val;

pub(super) enum RedirectStep {
    Fallthrough,
    Follow,
    Done(Response),
}

fn opaque_redirect(url_list: &[Url]) -> Response {
    Response {
        status: 0,
        headers: Vec::new(),
        body: ResponseBody::empty(),
        url_list: url_list.to_vec(),
        response_type: ResponseType::OpaqueRedirect,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn process_redirect(
    request: &Request,
    raw_headers: &[(String, String)],
    status: u16,
    secure_context: bool,
    cx: &FetchContext,
    method: &mut Method,
    body: &mut Option<Bytes>,
    base_headers: &mut Vec<(String, String)>,
    current_url: &mut Url,
    url_list: &mut Vec<Url>,
    redirects_remaining: &mut u32,
    origin_tainted: &mut bool,
    referrer_policy: &mut ReferrerPolicy,
) -> RedirectStep {
    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
        return RedirectStep::Fallthrough;
    }
    let location = header_val(raw_headers, "location").map(str::to_owned);
    match (request.redirect, &location) {
        (RedirectMode::Error, None) => return RedirectStep::Done(Response::network_error()),
        (RedirectMode::Manual, None) => return RedirectStep::Done(opaque_redirect(url_list)),
        _ => {},
    }
    let Some(location) = location else {
        return RedirectStep::Fallthrough;
    };

    let req_cross = *origin_tainted
        || request
            .origin
            .as_ref()
            .is_some_and(|o| *o != current_url.origin());
    if req_cross
        && matches!(request.mode, RequestMode::Cors)
        && matches!(
            cors::evaluate(
                request.origin.as_ref(),
                current_url,
                request.mode,
                request.credentials,
                raw_headers,
            ),
            cors::Taint::Blocked
        )
    {
        return RedirectStep::Done(Response::network_error());
    }
    if req_cross
        && matches!(request.mode, RequestMode::NoCors)
        && !matches!(request.redirect, RedirectMode::Follow)
    {
        return RedirectStep::Done(Response::network_error());
    }

    match request.redirect {
        RedirectMode::Error => RedirectStep::Done(Response::network_error()),
        RedirectMode::Manual => RedirectStep::Done(opaque_redirect(url_list)),
        RedirectMode::Follow => {
            if *redirects_remaining == 0 {
                return RedirectStep::Done(Response::network_error());
            }
            let Ok(mut next) = current_url.join(&location) else {
                return RedirectStep::Done(Response::network_error());
            };
            if next.fragment().is_none() {
                next.set_fragment(current_url.fragment());
            }
            if (!next.username().is_empty() || next.password().is_some())
                && !matches!(request.mode, RequestMode::Navigate)
            {
                return RedirectStep::Done(Response::network_error());
            }
            *redirects_remaining -= 1;
            if let Some(rp) = header_val(raw_headers, "referrer-policy") {
                *referrer_policy = referrer::policy_from_header(*referrer_policy, rp);
            }
            let crosses = current_url.origin() != next.origin();
            let already_foreign = *origin_tainted
                || request
                    .origin
                    .as_ref()
                    .is_some_and(|o| *o != current_url.origin());
            if crosses && already_foreign {
                *origin_tainted = true;
            }
            let prev_method = method.clone();
            *method = redirect_method(status, method.clone(), body);
            if *method != prev_method {
                base_headers.retain(|(k, _)| {
                    !matches!(
                        k.to_ascii_lowercase().as_str(),
                        "content-type"
                            | "content-length"
                            | "content-encoding"
                            | "content-language"
                            | "content-location"
                    )
                });
            }
            if crosses {
                base_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
            }
            *current_url = next;
            if resolve_mixed_content(
                current_url,
                request.destination,
                secure_context,
                request.upgrade_insecure_requests,
                cx,
            ) {
                return RedirectStep::Done(Response::network_error());
            }
            url_list.push(current_url.clone());
            RedirectStep::Follow
        },
    }
}

fn redirect_method(status: u16, method: Method, body: &mut Option<Bytes>) -> Method {
    match status {
        301 | 302 if method == Method::Post => {
            *body = None;
            Method::Get
        },
        303 if !matches!(method, Method::Get | Method::Head) => {
            *body = None;
            Method::Get
        },
        _ => method,
    }
}
