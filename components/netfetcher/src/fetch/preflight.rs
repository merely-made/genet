use url::Url;

use crate::FetchContext;
use crate::cors;
use crate::referrer;
use crate::request::{Credentials, Method, ReferrerPolicy};
use crate::transport::WireRequest;

use super::USER_AGENT;

pub(super) async fn run_preflight(
    cx: &FetchContext,
    target: &Url,
    origin: Option<&url::Origin>,
    method: &Method,
    requested_headers: &[String],
    credentials: Credentials,
    referrer: Option<&Url>,
    referrer_policy: ReferrerPolicy,
) -> Option<u64> {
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
    if let Some(r) = referrer {
        if let Some(value) = referrer::referrer_header(r, target, referrer_policy) {
            headers.push(("referer".to_owned(), value.to_string()));
        }
    }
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
    cors::preflight_verdict(origin, credentials, method, requested_headers, &raw.headers)
}
