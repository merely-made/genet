mod cache_phase;
mod clear_site_data;
mod exchange;
mod finalize;
pub(crate) mod metadata;
mod mixed_content;
mod origin_header;
mod preflight;
mod redirect;
mod request_headers;
mod resource_policy;
mod util;

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod tests;

use std::time::Instant;

use genet_wire::WireError;

use crate::cors;
use crate::filter::{Asked, Verdict};
use crate::request::{Credentials, Method, RequestMode};
use crate::same_site::{is_same_site, shares_domain};
use crate::{Destination, FetchContext, Request, Response, SameSiteContext};

use cache_phase::{CacheScope, Lookup};
use exchange::{Hop, ask_network};
use finalize::finalize_response;
use mixed_content::resolve_mixed_content;
use redirect::{RedirectStep, process_redirect};
use request_headers::assemble_request_headers;

pub(super) const USER_AGENT: &str = "Mozilla/5.0 (compatible; serval netfetcher)";

pub async fn fetch(request: Request, cx: &FetchContext) -> Response {
    let url = request.url.clone();
    let method = request.method.clone();
    let started = Instant::now();
    let response = fetch_inner(request, cx).await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if response.is_network_error() {
        let why = response.unreached.as_ref().map(ToString::to_string);
        tracing::warn!(target: "netfetcher", url = %url, ?method, elapsed_ms, why, "fetch network error");
    } else {
        tracing::debug!(target: "netfetcher", url = %url, status = response.status, elapsed_ms, "fetch complete");
    }
    response
}

fn belongs_to_page(request: &Request, url: &url::Url) -> bool {
    request.destination == Destination::Document
        || request
            .visited_page
            .as_ref()
            .is_none_or(|page| shares_domain(&page.origin(), url))
}

fn asked_from_the_same_site(request: &Request, url: &url::Url) -> bool {
    let visits_the_site = request.destination == Destination::Document
        || request
            .visited_page
            .as_ref()
            .is_none_or(|page| is_same_site(&page.origin(), url));
    visits_the_site
        && request
            .origin
            .as_ref()
            .is_none_or(|origin| is_same_site(origin, url))
}

fn asks_securely(request: &Request) -> bool {
    if request.destination == Destination::Document {
        return false;
    }
    let is_secure =
        |page: &Option<url::Url>| page.as_ref().is_some_and(|page| page.scheme() == "https");
    match &request.origin {
        Some(url::Origin::Tuple(scheme, ..)) if scheme == "https" => true,
        Some(url::Origin::Tuple(..)) => is_secure(&request.visited_page),
        Some(url::Origin::Opaque(_)) => {
            is_secure(&request.visited_page) || is_secure(&request.referrer)
        },
        None => false,
    }
}

async fn fetch_inner(request: Request, cx: &FetchContext) -> Response {
    if request.url.scheme() == "data" {
        return crate::data_url::process(&request.url, vec![request.url.clone()]);
    }
    let mut current_url = request.url.clone();
    let secure_context = asks_securely(&request);
    if resolve_mixed_content(
        &mut current_url,
        request.destination,
        secure_context,
        request.upgrade_insecure_requests,
        cx,
    ) {
        return Response::network_error();
    }
    let mut method = request.method.clone();
    let mut body = request.body.clone();
    let mut base_headers = request.headers.clone();
    let mut url_list = vec![current_url.clone()];
    let mut redirects_remaining = cx.redirect_limit;
    let mut origin_tainted = false;
    let mut referrer_policy = request.referrer_policy;
    let mut referrer = request.referrer.clone();
    let mut tainting_cors = false;
    let iframe = request.destination == Destination::Iframe;
    let mut cross_site_iframe = false;

    loop {
        if !cx.csp.allows_connect(&current_url) {
            return Response::network_error();
        }
        match cx.filter.judge(&Asked {
            url: &current_url,
            method: method.as_str(),
            destination: request.destination,
            origin: request.origin.as_ref(),
            visited_page: request.visited_page.as_ref(),
        }) {
            Verdict::Pass => {},
            Verdict::Block => return Response::filtered(current_url),
            Verdict::Rewrite(url) => {
                url_list.push(url.clone());
                current_url = url;
            },
        }

        let cross_origin = request
            .origin
            .as_ref()
            .is_some_and(|o| *o != current_url.origin());
        if cross_origin && matches!(request.mode, RequestMode::Cors) {
            tainting_cors = true;
        }
        if tainting_cors && cors::needs_preflight(&method, &base_headers) {
            let requested = cors::preflight_request_headers(&base_headers);
            let key =
                cors::preflight_key(request.origin.as_ref(), &current_url, &method, &requested);
            if !cx.preflight.check(&key) {
                match preflight::run_preflight(cx, &request, &current_url, &method, &requested)
                    .await
                {
                    Some(max_age) => cx.preflight.store(&key, max_age),
                    None => return Response::network_error(),
                }
            }
        }

        let same_origin = request
            .origin
            .as_ref()
            .is_none_or(|o| *o == current_url.origin());
        let of_the_page = belongs_to_page(&request, &current_url);
        let use_credentials = (of_the_page || cx.third_party_cookies)
            && match request.credentials {
                Credentials::Include => true,
                Credentials::Omit => false,
                Credentials::SameOrigin => same_origin,
            };
        let same_site = asked_from_the_same_site(&request, &current_url);
        cross_site_iframe |= iframe && !same_site;
        let cookies = use_credentials.then(|| SameSiteContext {
            same_site: same_site && !cross_site_iframe,
            top_level_navigation: !iframe
                && request.mode == RequestMode::Navigate
                && matches!(method, Method::Get | Method::Head | Method::Options),
        });

        let headers = assemble_request_headers(
            &request,
            cx,
            &url_list,
            &base_headers,
            &method,
            body.as_ref(),
            cookies,
            tainting_cors,
            origin_tainted,
            &mut referrer,
            referrer_policy,
        );
        let scope = CacheScope::of(
            &request,
            cx,
            &current_url,
            &method,
            &base_headers,
            use_credentials,
        );
        let answer = match scope.look_up(cx, &headers).await {
            Lookup::Serve(answer) => answer,
            Lookup::Refuse if scope.is_offline() => return Response::unreached(WireError::Offline),
            Lookup::Refuse => return Response::network_error(),
            Lookup::Ask(to_check) => {
                let hop = Hop {
                    url: &current_url,
                    method: &method,
                    body: body.as_ref(),
                    site: scope.site(),
                    cookies,
                };
                match ask_network(cx, &scope, hop, headers, to_check).await {
                    Ok(answer) => answer,
                    Err(why) => return Response::unreached(why),
                }
            },
        };

        if resource_policy::blocks(&request, &current_url, &answer.headers) {
            return Response::network_error();
        }

        match process_redirect(
            &request,
            &answer.headers,
            answer.status,
            secure_context,
            cx,
            &mut method,
            &mut body,
            &mut base_headers,
            &mut current_url,
            &mut url_list,
            &mut redirects_remaining,
            &mut origin_tainted,
            &mut referrer_policy,
        ) {
            RedirectStep::Done(response) => return response,
            RedirectStep::Follow => continue,
            RedirectStep::Fallthrough => {},
        }

        let mut response = finalize_response(&request, cx, answer, &current_url, url_list).await;
        response.referrer = referrer;
        return response;
    }
}
