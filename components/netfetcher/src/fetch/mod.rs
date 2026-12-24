mod cache_phase;
mod finalize;
mod mixed_content;
mod preflight;
mod redirect;
mod request_headers;
mod util;

#[cfg(test)]
mod tests;

use std::time::{Instant, SystemTime};

use crate::cache;
use crate::cors;
use crate::request::{CacheMode, Credentials, Method, RequestMode};
use crate::transport::WireRequest;
use crate::{Destination, FetchContext, Request, Response, SameSiteContext};

use cache_phase::{CacheProbe, probe_cache};
use finalize::{finalize_response, record_response_metadata};
use mixed_content::{is_iframe_same_site, is_same_site, resolve_mixed_content};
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
        tracing::warn!(target: "netfetcher", url = %url, ?method, elapsed_ms, "fetch network error");
    } else {
        tracing::debug!(target: "netfetcher", url = %url, status = response.status, elapsed_ms, "fetch complete");
    }
    response
}

async fn fetch_inner(request: Request, cx: &FetchContext) -> Response {
    if request.url.scheme() == "data" {
        return crate::data_url::process(&request.url, vec![request.url.clone()]);
    }
    let mut current_url = request.url.clone();
    let secure_context = match &request.origin {
        Some(url::Origin::Tuple(scheme, ..)) => scheme == "https",
        Some(url::Origin::Opaque(_)) => request
            .referrer
            .as_ref()
            .is_some_and(|page| page.scheme() == "https"),
        None => false,
    };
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

    let now = SystemTime::now();
    let mode = request.cache;
    let mut cache_key = (!iframe
        && cx.cache.enabled()
        && matches!(method, Method::Get)
        && mode != CacheMode::NoStore)
        .then(|| cache::cache_key("GET", &current_url));
    let mut revalidate = match probe_cache(cx, cache_key.as_deref(), mode, now, &url_list) {
        CacheProbe::Serve(response) => return response,
        CacheProbe::Proceed { revalidate } => revalidate,
    };

    loop {
        if !cx.csp.allows_connect(&current_url) {
            return Response::network_error();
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
                match preflight::run_preflight(
                    cx,
                    &current_url,
                    request.origin.as_ref(),
                    &method,
                    &requested,
                    request.credentials,
                    request.referrer.as_ref(),
                    request.referrer_policy,
                )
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
        let use_credentials = match request.credentials {
            Credentials::Include => true,
            Credentials::Omit => false,
            Credentials::SameOrigin => same_origin,
        };
        cross_site_iframe |= iframe && !is_iframe_same_site(request.origin.as_ref(), &current_url);
        let cookie_context = use_credentials.then(|| SameSiteContext {
            same_site: if iframe {
                !cross_site_iframe
            } else {
                is_same_site(request.origin.as_ref(), &current_url)
            },
            top_level_navigation: !iframe && matches!(request.mode, RequestMode::Navigate),
        });

        let req_headers = assemble_request_headers(
            &request,
            cx,
            &current_url,
            &base_headers,
            &method,
            body.as_ref(),
            mode,
            cookie_context,
            url_list.len() == 1,
            &revalidate,
            origin_tainted,
            &mut referrer,
            referrer_policy,
        );

        let prefer_h3 = current_url.scheme() == "https"
            && current_url
                .host_str()
                .and_then(|h| cx.alt_svc.h3_port(h))
                .is_some();
        let raw = match cx
            .transport
            .send(WireRequest {
                url: current_url.clone(),
                method: method.clone(),
                headers: req_headers,
                body: body.clone(),
                prefer_h3,
            })
            .await
        {
            Some(raw) => raw,
            None => return Response::network_error(),
        };
        let status = raw.status;

        record_response_metadata(
            cx,
            &current_url,
            use_credentials,
            cross_site_iframe,
            &raw.headers,
        );

        match process_redirect(
            &request,
            &raw.headers,
            status,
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
            RedirectStep::Follow => {
                cache_key = None;
                continue;
            },
            RedirectStep::Fallthrough => {},
        }

        if status == 304 {
            if let (Some(key), Some(entry)) = (cache_key.as_deref(), revalidate.take()) {
                let refreshed = cache::refresh(entry, &raw.headers, now);
                cx.cache.put(key, refreshed.clone());
                return cache::to_response(refreshed, url_list);
            }
        }

        return finalize_response(
            &request,
            cx,
            raw,
            &current_url,
            cache_key.as_deref(),
            now,
            status,
            url_list,
        )
        .await;
    }
}
