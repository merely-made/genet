use std::time::SystemTime;

use bytes::Bytes;
use genet_wire::WireError;
use url::Url;

use crate::cache::StoredResponse;
use crate::cache::rules;
use crate::decode::decode_stream;
use crate::request::Method;
use crate::response::CacheState;
use crate::transport::{RawResponse, WireRequest};
use crate::{FetchContext, SameSiteContext};

use super::cache_phase::{Answer, CacheScope, Exchange};
use super::clear_site_data;
use super::finalize::record_response_metadata;
use super::util::header_val;

pub(super) struct Hop<'a> {
    pub(super) url: &'a Url,
    pub(super) method: &'a Method,
    pub(super) body: Option<&'a Bytes>,
    pub(super) site: &'a str,
    pub(super) cookies: Option<SameSiteContext>,
}

pub(super) async fn ask_network(
    cx: &FetchContext,
    scope: &CacheScope,
    hop: Hop<'_>,
    sent: Vec<(String, String)>,
    to_check: Option<StoredResponse>,
) -> Result<Answer, WireError> {
    let mut headers = sent.clone();
    if let Some(stored) = &to_check {
        headers.extend(rules::conditions(stored));
    }
    let asked_at = SystemTime::now();
    let RawResponse {
        status,
        headers,
        body,
    } = cx
        .transport
        .send(WireRequest {
            url: hop.url.clone(),
            method: hop.method.clone(),
            headers,
            body: hop.body.cloned(),
            h3: cx.alt_svc.route(hop.site, hop.url),
        })
        .await?;
    record_response_metadata(cx, &hop, &headers);
    clear_site_data::obey(cx, &hop, &headers);
    let exchange = Exchange {
        url: hop.url,
        method: hop.method,
        sent: &sent,
        status,
        received: &headers,
        asked_at,
        received_at: SystemTime::now(),
    };
    if status == 304
        && let Some(stored) = to_check
    {
        return Ok(scope.freshen(cx, stored, &exchange));
    }
    let has_body = *hop.method != Method::Head && !matches!(status, 204 | 205 | 304);
    let encoding = header_val(&headers, "content-encoding").filter(|_| has_body);
    let body = scope.keep(cx, &exchange, decode_stream(encoding, body));
    Ok(Answer {
        status,
        headers,
        body,
        cache_state: CacheState::None,
    })
}
