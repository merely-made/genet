use bytes::BytesMut;
use url::Url;

use crate::cookie_jar::accepts_cross_site_cookie;
use crate::cors;
use crate::response::{Internal, ResponseBody, ResponseType};
use crate::{Destination, FetchContext, Request, Response};
use crate::{altsvc, hsts};

use super::cache_phase::Answer;
use super::exchange::Hop;
use super::nosniff::refuses_sheet;
use super::util::header_val;

pub(super) fn record_response_metadata(
    cx: &FetchContext,
    hop: &Hop<'_>,
    raw_headers: &[(String, String)],
) {
    let current_url = hop.url;
    if let Some(context) = hop.cookies {
        let own_site = context.same_site || context.top_level_navigation;
        for (name, value) in raw_headers {
            if name.eq_ignore_ascii_case("set-cookie")
                && (own_site || accepts_cross_site_cookie(current_url, value))
            {
                cx.cookies.set_cookie(current_url, value);
            }
        }
    }

    if current_url.scheme() != "https" {
        return;
    }
    if let Some(sts) = header_val(raw_headers, "strict-transport-security") {
        if let Some((max_age, include_subdomains)) = hsts::parse_sts(sts) {
            if let Some(url::Host::Domain(host)) = current_url.host() {
                cx.hsts.record(host, max_age, include_subdomains);
            }
        }
    }
    altsvc::note_offers(cx.alt_svc.as_ref(), hop.site, current_url, raw_headers);
}

pub(super) async fn finalize_response(
    request: &Request,
    cx: &FetchContext,
    answer: Answer,
    current_url: &Url,
    url_list: Vec<Url>,
) -> Response {
    let Answer {
        status,
        headers,
        body,
        cache_state,
    } = answer;
    if refuses_sheet(request.destination, &headers) {
        return Response::network_error();
    }
    let response_type = match cors::evaluate(
        request.origin.as_ref(),
        current_url,
        request.mode,
        request.credentials,
        &headers,
    ) {
        cors::Taint::Basic => ResponseType::Basic,
        cors::Taint::Cors => ResponseType::Cors,
        cors::Taint::Opaque => ResponseType::Opaque,
        cors::Taint::Blocked => return Response::network_error(),
    };
    let checked = genet_sri::is_enforced(&request.integrity);
    if checked && response_type == ResponseType::Opaque {
        return Response::network_error();
    }
    let mut body = ResponseBody::new(body);
    if checked {
        body = match checked_body(request, cx, body).await {
            Some(body) => body,
            None => return Response::network_error(),
        };
    }
    let (shown_status, shown_headers, internal) = match response_type {
        _ if request.destination == Destination::Script => (status, headers, None),
        ResponseType::Opaque => (0, Vec::new(), Some(Internal { status, headers })),
        ResponseType::Cors => {
            let shown = cors::filter_cors_response_headers(headers.clone());
            (status, shown, Some(Internal { status, headers }))
        },
        _ => (status, headers, None),
    };
    Response {
        cache_state,
        internal,
        ..Response::new(shown_status, shown_headers, body, url_list, response_type)
    }
}

async fn checked_body(
    request: &Request,
    cx: &FetchContext,
    mut body: ResponseBody,
) -> Option<ResponseBody> {
    let mut bytes = BytesMut::new();
    while let Some(chunk) = body.next_chunk().await {
        let chunk = chunk.ok()?;
        let room = cx
            .response_max_body_bytes
            .map_or(usize::MAX, |most| most.saturating_sub(bytes.len()));
        if chunk.len() > room {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let bytes = bytes.freeze();
    genet_sri::matches(&request.integrity, &bytes).then(|| ResponseBody::from_bytes(bytes))
}
