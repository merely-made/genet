use std::time::{Duration, SystemTime};

use super::directives::{Directives, delta_seconds};
use super::{StoredResponse, header, members, vary_of};
use crate::request::Method;

const LONGEST_GUESS: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const GUESS_DIVISOR: u32 = 10;

const NOT_STORED: [&str; 14] = [
    "alt-svc",
    "clear-site-data",
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authentication-info",
    "proxy-authorization",
    "proxy-connection",
    "set-cookie",
    "strict-transport-security",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

const TIED_TO_THE_BODY: [&str; 3] = ["content-encoding", "content-length", "content-range"];

const CONDITIONS: [&str; 5] = [
    "if-modified-since",
    "if-none-match",
    "if-unmodified-since",
    "if-match",
    "if-range",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Use,
    Revalidate,
}

pub(crate) fn is_conditional(headers: &[(String, String)]) -> bool {
    CONDITIONS
        .iter()
        .any(|name| header(headers, name).is_some())
}

pub(crate) fn is_unsafe(method: &Method) -> bool {
    match method {
        Method::Get | Method::Head | Method::Options => false,
        Method::Other(name) => name != "TRACE",
        _ => true,
    }
}

pub(crate) fn wants_nothing_stored(request: &[(String, String)]) -> bool {
    Directives::of(request).has("no-store")
}

pub(crate) fn wants_only_stored(request: &[(String, String)]) -> bool {
    Directives::of(request).has("only-if-cached")
}

pub(crate) fn is_storable(status: u16, headers: &[(String, String)]) -> bool {
    if status < 200 || matches!(status, 206 | 304) {
        return false;
    }
    let control = Directives::of(headers);
    if control.has("no-store") {
        return false;
    }
    states_freshness(headers)
        || control.has("public")
        || control.has("private")
        || is_kept_by_default(status)
}

pub(crate) fn states_freshness(headers: &[(String, String)]) -> bool {
    Directives::of(headers).has("max-age") || header(headers, "expires").is_some()
}

fn is_kept_by_default(status: u16) -> bool {
    matches!(
        status,
        200 | 203 | 204 | 300 | 301 | 308 | 404 | 405 | 410 | 414 | 501
    )
}

pub(crate) fn stored(
    status: u16,
    headers: &[(String, String)],
    request: &[(String, String)],
    asked_at: SystemTime,
    received_at: SystemTime,
) -> StoredResponse {
    let headers = without_unstored(headers);
    StoredResponse {
        status,
        vary: vary_of(&headers, request),
        initial_age: initial_age(&headers, asked_at, received_at),
        headers,
        body: bytes::Bytes::new(),
        received_at,
    }
}

fn without_unstored(headers: &[(String, String)]) -> Vec<(String, String)> {
    let control = Directives::of(headers);
    let named: Vec<&str> = members(headers, "connection")
        .chain(control.fields("no-cache"))
        .collect();
    headers
        .iter()
        .filter(|(name, _)| {
            !NOT_STORED
                .iter()
                .any(|held| name.eq_ignore_ascii_case(held))
                && !named.iter().any(|held| name.eq_ignore_ascii_case(held))
        })
        .cloned()
        .collect()
}

pub(crate) fn freshen(
    stored: &mut StoredResponse,
    headers: &[(String, String)],
    request: &[(String, String)],
    asked_at: SystemTime,
    received_at: SystemTime,
) {
    let news: Vec<(String, String)> = without_unstored(headers)
        .into_iter()
        .filter(|(name, _)| {
            !TIED_TO_THE_BODY
                .iter()
                .any(|held| name.eq_ignore_ascii_case(held))
        })
        .collect();
    stored.headers.retain(|(name, _)| {
        !name.eq_ignore_ascii_case("age")
            && !name.eq_ignore_ascii_case("date")
            && !news.iter().any(|(new, _)| new.eq_ignore_ascii_case(name))
    });
    stored.headers.extend(news);
    stored.vary = vary_of(&stored.headers, request);
    stored.initial_age = initial_age(&stored.headers, asked_at, received_at);
    stored.received_at = received_at;
}

pub(crate) fn conditions(stored: &StoredResponse) -> Vec<(String, String)> {
    [
        ("etag", "if-none-match"),
        ("last-modified", "if-modified-since"),
    ]
    .into_iter()
    .filter_map(|(held, asked)| {
        header(&stored.headers, held).map(|value| (asked.to_owned(), value.to_owned()))
    })
    .collect()
}

pub(crate) fn judge(
    stored: &StoredResponse,
    request: &[(String, String)],
    now: SystemTime,
) -> Verdict {
    let asked = Directives::of(request);
    let control = Directives::of(&stored.headers);
    let pragma = |headers| members(headers, "pragma").any(|v| v.eq_ignore_ascii_case("no-cache"));
    let asked_afresh =
        asked.has("no-cache") || (header(request, "cache-control").is_none() && pragma(request));
    let always_checked =
        control.has_bare("no-cache") || (pragma(&stored.headers) && !control.has("immutable"));
    if asked_afresh || always_checked {
        return Verdict::Revalidate;
    }
    let age = age(stored, now);
    if asked.seconds("max-age").is_some_and(|most| age > most) {
        return Verdict::Revalidate;
    }
    let lifetime = lifetime(stored);
    let margin = asked.seconds("min-fresh").unwrap_or_default();
    if lifetime > age.saturating_add(margin) {
        return Verdict::Use;
    }
    let stale_for = age.saturating_sub(lifetime);
    let tolerated = asked.has_bare("max-stale")
        || asked
            .seconds("max-stale")
            .is_some_and(|most| stale_for <= most);
    if tolerated && !control.has("must-revalidate") {
        Verdict::Use
    } else {
        Verdict::Revalidate
    }
}

pub(crate) fn age(stored: &StoredResponse, now: SystemTime) -> Duration {
    let held = now.duration_since(stored.received_at).unwrap_or_default();
    stored.initial_age.saturating_add(held)
}

fn initial_age(
    headers: &[(String, String)],
    asked_at: SystemTime,
    received_at: SystemTime,
) -> Duration {
    let apparent = date(headers, "date")
        .and_then(|sent| received_at.duration_since(sent).ok())
        .unwrap_or_default();
    let stated = header(headers, "age").and_then(delta_seconds).unwrap_or(0);
    let delay = received_at.duration_since(asked_at).unwrap_or_default();
    apparent.max(Duration::from_secs(stated).saturating_add(delay))
}

pub(crate) fn lifetime(stored: &StoredResponse) -> Duration {
    let control = Directives::of(&stored.headers);
    if let Some(stated) = control.seconds("max-age") {
        return stated;
    }
    let sent = date(&stored.headers, "date").unwrap_or(stored.received_at);
    if header(&stored.headers, "expires").is_some() {
        return date(&stored.headers, "expires")
            .and_then(|end| end.duration_since(sent).ok())
            .unwrap_or_default();
    }
    if !is_kept_by_default(stored.status) && !control.has("public") {
        return Duration::ZERO;
    }
    date(&stored.headers, "last-modified")
        .and_then(|changed| sent.duration_since(changed).ok())
        .map_or(Duration::ZERO, |unchanged| {
            (unchanged / GUESS_DIVISOR).min(LONGEST_GUESS)
        })
}

fn date(headers: &[(String, String)], name: &str) -> Option<SystemTime> {
    httpdate::parse_http_date(header(headers, name)?.trim()).ok()
}
