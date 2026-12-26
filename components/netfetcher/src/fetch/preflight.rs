use url::Url;

use crate::cors;
use crate::referrer;
use crate::request::Method;
use crate::transport::WireRequest;
use crate::{FetchContext, Request};

use super::USER_AGENT;
use super::metadata::metadata_headers;

pub(super) async fn run_preflight(
    cx: &FetchContext,
    request: &Request,
    target: &Url,
    method: &Method,
    requested_headers: &[String],
) -> Option<u64> {
    let origin = request.origin.as_ref();
    let mut headers = vec![
        ("accept".to_owned(), "*/*".to_owned()),
        ("user-agent".to_owned(), USER_AGENT.to_owned()),
        (
            "access-control-request-method".to_owned(),
            method.as_str().to_owned(),
        ),
    ];
    if let Some(o) = origin {
        headers.push(("origin".to_owned(), o.ascii_serialization()));
    }
    if let Some(r) = &request.referrer {
        if let Some(value) = referrer::referrer_header(r, target, request.referrer_policy) {
            headers.push(("referer".to_owned(), value.to_string()));
        }
    }
    headers.extend(metadata_headers(request, std::slice::from_ref(target)));
    if !requested_headers.is_empty() {
        headers.push((
            "access-control-request-headers".to_owned(),
            requested_headers.join(","),
        ));
    }
    let raw = cx
        .transport
        .send(WireRequest {
            url: target.clone(),
            method: Method::Options,
            headers,
            body: None,
            h3: None,
        })
        .await
        .ok()?;
    if !(200..300).contains(&raw.status) {
        return None;
    }
    cors::preflight_verdict(
        origin,
        request.credentials,
        method,
        requested_headers,
        &raw.headers,
    )
}
