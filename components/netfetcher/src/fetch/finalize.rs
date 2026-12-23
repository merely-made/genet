use std::time::SystemTime;

use bytes::BytesMut;
use url::Url;

use crate::cache;
use crate::cookie_jar::accepts_cross_site_iframe_cookie;
use crate::cors;
use crate::decode::decode_stream;
use crate::response::{ResponseBody, ResponseType};
use crate::{FetchContext, Request, Response};
use crate::{altsvc, hsts};

use crate::transport::RawResponse;

use super::cache_phase::{CachingBody, over_cache_size_cap, strip_body_encoding_headers};
use super::util::header_val;

pub(super) fn record_response_metadata(
    cx: &FetchContext,
    current_url: &Url,
    use_credentials: bool,
    cross_site_iframe: bool,
    raw_headers: &[(String, String)],
) {
    if use_credentials {
        for (name, value) in raw_headers {
            if name.eq_ignore_ascii_case("set-cookie")
                && (!cross_site_iframe || accepts_cross_site_iframe_cookie(current_url, value))
            {
                cx.cookies.set_cookie(current_url, value);
            }
        }
    }

    if current_url.scheme() == "https" {
        if let Some(sts) = header_val(raw_headers, "strict-transport-security") {
            if let Some((max_age, include_subdomains)) = hsts::parse_sts(sts) {
                if let Some(url::Host::Domain(host)) = current_url.host() {
                    cx.hsts.record(host, max_age, include_subdomains);
                }
            }
        }
    }

    if let Some(host) = current_url.host_str() {
        if let Some(value) = header_val(raw_headers, "alt-svc") {
            match altsvc::parse_alt_svc(value) {
                altsvc::AltSvc::H3 { port, max_age } => cx.alt_svc.record_h3(host, port, max_age),
                altsvc::AltSvc::Clear => cx.alt_svc.clear(host),
                altsvc::AltSvc::None => {},
            }
        }
    }
}

pub(super) async fn finalize_response(
    request: &Request,
    cx: &FetchContext,
    raw: RawResponse,
    current_url: &Url,
    cache_key: Option<&str>,
    now: SystemTime,
    status: u16,
    url_list: Vec<Url>,
) -> Response {
    let content_encoding = header_val(&raw.headers, "content-encoding").map(str::to_owned);
    let response_type = match cors::evaluate(
        request.origin.as_ref(),
        current_url,
        request.mode,
        request.credentials,
        &raw.headers,
    ) {
        cors::Taint::Basic => ResponseType::Basic,
        cors::Taint::Cors => ResponseType::Cors,
        cors::Taint::Opaque => ResponseType::Opaque,
        cors::Taint::Blocked => return Response::network_error(),
    };
    if matches!(response_type, ResponseType::Opaque) {
        if genet_sri::is_enforced(&request.integrity) {
            return Response::network_error();
        }
        return Response {
            status: 0,
            headers: Vec::new(),
            body: ResponseBody::new(decode_stream(content_encoding.as_deref(), raw.body)),
            url_list,
            response_type: ResponseType::Opaque,
        };
    }
    let headers = if matches!(response_type, ResponseType::Cors) {
        cors::filter_cors_response_headers(raw.headers)
    } else {
        raw.headers
    };
    let body = decode_stream(content_encoding.as_deref(), raw.body);

    if genet_sri::is_enforced(&request.integrity) {
        let mut body = ResponseBody::new(body);
        let mut bytes = BytesMut::new();
        while let Some(chunk) = body.next_chunk().await {
            let Ok(chunk) = chunk else {
                return Response::network_error();
            };
            if cx.response_max_body_bytes.is_some_and(|max| {
                chunk.len() > max.saturating_sub(bytes.len())
            }) {
                return Response::network_error();
            }
            bytes.extend_from_slice(&chunk);
        }
        let bytes = bytes.freeze();
        if !genet_sri::matches(&request.integrity, &bytes) {
            return Response::network_error();
        }
        return Response {
            status,
            headers,
            body: ResponseBody::from_bytes(bytes),
            url_list,
            response_type,
        };
    }

    if let Some(key) = cache_key {
        if cache::is_cacheable(status, &headers) && !over_cache_size_cap(cx, &headers) {
            let mut stored_headers = headers;
            strip_body_encoding_headers(&mut stored_headers);
            let caching = CachingBody {
                inner: body,
                acc: BytesMut::new(),
                max_body_bytes: cx.cache_max_body_bytes,
                cache: cx.cache.clone(),
                key: key.to_owned(),
                status,
                headers: stored_headers.clone(),
                stored_at: now,
                poisoned: false,
                done: false,
            };
            return Response {
                status,
                headers: stored_headers,
                body: ResponseBody::new(Box::pin(caching)),
                url_list,
                response_type,
            };
        }
    }

    Response {
        status,
        headers,
        body: ResponseBody::new(body),
        url_list,
        response_type,
    }
}
