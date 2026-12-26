use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::SystemTime;

use bytes::{Bytes, BytesMut};
use futures_util::Stream;
use url::Url;

use crate::cache::rules::{self, Verdict};
use crate::cache::{self, CacheKey, HttpCache, StoredResponse};
use crate::request::{CacheMode, Destination, Method};
use crate::response::{BodyStream, CacheState};
use crate::{FetchContext, Request};

use super::clear_site_data::empties_the_cache;
use super::util::header_val;

pub(super) struct Answer {
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: BodyStream,
    pub(super) cache_state: CacheState,
}

impl Answer {
    fn stored(stored: StoredResponse, cache_state: CacheState) -> Self {
        let body = stored.body;
        Self {
            status: stored.status,
            headers: stored.headers,
            body: Box::pin(futures_util::stream::iter(
                (!body.is_empty()).then_some(Ok(body)),
            )),
            cache_state,
        }
    }

    fn gateway_timeout() -> Self {
        Self {
            status: 504,
            headers: Vec::new(),
            body: Box::pin(futures_util::stream::empty()),
            cache_state: CacheState::Local,
        }
    }
}

pub(super) enum Lookup {
    Serve(Answer),
    Ask(Option<StoredResponse>),
    Refuse,
}

pub(super) struct CacheScope {
    site: Option<String>,
    key: Option<CacheKey>,
    mode: CacheMode,
    reads: bool,
    writes: bool,
    headers_only: bool,
    offline: bool,
}

impl CacheScope {
    pub(super) fn of(
        request: &Request,
        cx: &FetchContext,
        url: &Url,
        method: &Method,
        headers: &[(String, String)],
        credentials: bool,
    ) -> Self {
        let site = if request.destination == Destination::Document {
            cache::site_of(url)
        } else {
            request.visited_page.as_ref().and_then(cache::site_of)
        };
        let key = site.clone().filter(|_| cx.cache.enabled()).map(|site| {
            let frame = request.destination == Destination::Iframe;
            CacheKey::new(site, url, frame, credentials)
        });
        let own_conditions = rules::is_conditional(headers);
        let mode = effective_mode(request.cache, own_conditions);
        let bypassed = own_conditions
            || mode == CacheMode::NoStore
            || rules::wants_nothing_stored(headers);
        let retrieves = matches!(method, Method::Get | Method::Head);
        Self {
            reads: !bypassed && retrieves && mode != CacheMode::Reload,
            writes: !bypassed && matches!(method, Method::Get | Method::Post | Method::Patch),
            headers_only: *method == Method::Head,
            offline: !cx.transport.network().reaches(url),
            site,
            key,
            mode,
        }
    }

    pub(super) fn site(&self) -> &str {
        self.site.as_deref().unwrap_or_default()
    }

    pub(super) fn is_offline(&self) -> bool {
        self.offline
    }

    pub(super) async fn look_up(&self, cx: &FetchContext, headers: &[(String, String)]) -> Lookup {
        let stored = match &self.key {
            Some(key) if self.reads => cx.cache.get(key).await,
            _ => Vec::new(),
        };
        let choice = cache::choose(stored, headers);
        let whatever_age =
            self.offline || matches!(self.mode, CacheMode::ForceCache | CacheMode::OnlyIfCached);
        let mut to_check = None;
        if let Some(mut choice) = choice {
            let usable = choice.matches
                && (self.offline || self.mode != CacheMode::NoCache)
                && (whatever_age
                    || rules::judge(&choice.stored, headers, SystemTime::now()) == Verdict::Use);
            let whole = header_val(headers, "range").is_none();
            if self.headers_only {
                choice.stored.body.clear();
            }
            if usable && (whole || self.headers_only) {
                return Lookup::Serve(Answer::stored(choice.stored, CacheState::Local));
            }
            if usable && let Some(part) = cache::part_of(&choice.stored, headers) {
                return Lookup::Serve(Answer::stored(part, CacheState::Local));
            }
            let can_check = whole && !self.headers_only;
            to_check = (can_check && !rules::conditions(&choice.stored).is_empty())
                .then_some(choice.stored);
        }
        if self.offline || self.mode == CacheMode::OnlyIfCached {
            return Lookup::Refuse;
        }
        if rules::wants_only_stored(headers) {
            return Lookup::Serve(Answer::gateway_timeout());
        }
        Lookup::Ask(to_check)
    }

    pub(super) fn freshen(
        &self,
        cx: &FetchContext,
        mut stored: StoredResponse,
        exchange: &Exchange<'_>,
    ) -> Answer {
        rules::freshen(
            &mut stored,
            exchange.received,
            exchange.sent,
            exchange.asked_at,
            exchange.received_at,
        );
        if let Some(key) = &self.key
            && self.writes
            && !empties_the_cache(exchange.url, exchange.received)
        {
            cx.cache.put(key, stored.clone());
        }
        Answer::stored(stored, CacheState::Validated)
    }

    pub(super) fn keep(
        &self,
        cx: &FetchContext,
        exchange: &Exchange<'_>,
        body: BodyStream,
    ) -> BodyStream {
        let Some(key) = &self.key else {
            return body;
        };
        let received = exchange.received;
        if rules::is_unsafe(exchange.method) && (200..400).contains(&exchange.status) {
            forget_changed(cx, key, exchange);
        }
        let answers_a_get = match exchange.method {
            Method::Get => true,
            Method::Post | Method::Patch => {
                rules::states_freshness(received)
                    && header_val(received, "content-location")
                        .and_then(|place| exchange.url.join(place).ok())
                        .is_some_and(|place| {
                            without_fragment(&place) == without_fragment(exchange.url)
                        })
            },
            _ => false,
        };
        if !self.writes
            || !answers_a_get
            || !rules::is_storable(exchange.status, received)
            || empties_the_cache(exchange.url, received)
            || over_cache_size_cap(cx, received)
        {
            return body;
        }
        let stored = rules::stored(
            exchange.status,
            received,
            exchange.sent,
            exchange.asked_at,
            exchange.received_at,
        );
        let has_no_body = matches!(exchange.status, 204 | 205)
            || is_followed(exchange.status, received)
            || header_val(received, "content-length").is_some_and(|length| length.trim() == "0");
        if has_no_body {
            cx.cache.put(key, stored);
            return body;
        }
        Box::pin(CachingBody {
            inner: body,
            kept: Some(Kept {
                bytes: BytesMut::new(),
                stored,
                key: key.clone(),
                cache: cx.cache.clone(),
                most: cx.cache_max_body_bytes,
            }),
        })
    }
}

fn without_fragment(url: &Url) -> &str {
    &url[..url::Position::AfterQuery]
}

fn effective_mode(mode: CacheMode, own_conditions: bool) -> CacheMode {
    if mode == CacheMode::Default && own_conditions {
        CacheMode::NoStore
    } else {
        mode
    }
}

pub(super) fn mode_headers(
    mode: CacheMode,
    headers: &[(String, String)],
) -> impl Iterator<Item = (String, String)> {
    let added: &[(&str, &str)] = match effective_mode(mode, rules::is_conditional(headers)) {
        CacheMode::NoCache => &[("cache-control", "max-age=0")],
        CacheMode::NoStore | CacheMode::Reload => {
            &[("pragma", "no-cache"), ("cache-control", "no-cache")]
        },
        CacheMode::Default | CacheMode::ForceCache | CacheMode::OnlyIfCached => &[],
    };
    added
        .iter()
        .filter(|(name, _)| header_val(headers, name).is_none())
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect::<Vec<_>>()
        .into_iter()
}

fn is_followed(status: u16, headers: &[(String, String)]) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308) && header_val(headers, "location").is_some()
}

fn forget_changed(cx: &FetchContext, key: &CacheKey, exchange: &Exchange<'_>) {
    let named = ["location", "content-location"]
        .into_iter()
        .filter_map(|name| header_val(exchange.received, name))
        .filter_map(|place| exchange.url.join(place).ok())
        .filter(|place| place.origin() == exchange.url.origin());
    for url in std::iter::once(exchange.url.clone()).chain(named) {
        let changed = CacheKey::new(key.site.clone(), &url, false, false);
        for sibling in changed.siblings() {
            cx.cache.remove(&sibling);
        }
    }
}

pub(super) struct Exchange<'a> {
    pub(super) url: &'a Url,
    pub(super) method: &'a Method,
    pub(super) sent: &'a [(String, String)],
    pub(super) status: u16,
    pub(super) received: &'a [(String, String)],
    pub(super) asked_at: SystemTime,
    pub(super) received_at: SystemTime,
}

fn over_cache_size_cap(cx: &FetchContext, headers: &[(String, String)]) -> bool {
    header_val(headers, "content-length")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .is_some_and(|len| len > cx.cache_max_body_bytes)
}

struct CachingBody {
    inner: BodyStream,
    kept: Option<Kept>,
}

struct Kept {
    bytes: BytesMut,
    stored: StoredResponse,
    key: CacheKey,
    cache: Arc<dyn HttpCache>,
    most: u64,
}

impl Kept {
    fn takes(&mut self, chunk: &[u8]) -> bool {
        let fits = (self.bytes.len() as u64).saturating_add(chunk.len() as u64) <= self.most;
        if fits {
            self.bytes.extend_from_slice(chunk);
        }
        fits
    }

    fn store(mut self) {
        self.stored.body = self.bytes.freeze();
        self.cache.put(&self.key, self.stored);
    }
}

impl Stream for CachingBody {
    type Item = io::Result<Bytes>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        let next = std::task::ready!(this.inner.as_mut().poll_next(cx));
        match &next {
            Some(Ok(chunk)) => {
                this.kept = this.kept.take_if(|kept| kept.takes(chunk));
            },
            Some(Err(_)) => this.kept = None,
            None => {
                if let Some(kept) = this.kept.take() {
                    kept.store();
                }
            },
        }
        Poll::Ready(next)
    }
}
