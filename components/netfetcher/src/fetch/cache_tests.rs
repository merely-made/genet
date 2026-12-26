mod filtered;
mod offline;
mod site_rules;
mod storage;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use genet_wire::Network;
use url::Url;

use super::*;
use crate::cache::{HttpCache, InMemoryHttpCache};
use crate::request::{CacheMode, Method, RedirectMode};
use crate::transport::{RawResponse, Transport, TransportFuture, WireRequest};
use crate::{CacheState, H3Route, ResponseType};

const NEWS: &str = "https://news.example/today";
const SHOP: &str = "https://shop.example/";
const PICTURE: &str = "https://cdn.example/a.png";

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<std::io::Result<Bytes>>,
}

fn reply(status: u16, headers: &[(&str, &str)], body: &'static [u8]) -> Reply {
    Reply {
        status,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: vec![Ok(Bytes::from_static(body))],
    }
}

fn lasting(body: &'static [u8]) -> Reply {
    reply(200, &[("cache-control", "max-age=300")], body)
}

#[derive(Clone, Default)]
struct Server {
    replies: Arc<Mutex<VecDeque<Reply>>>,
    asked: Arc<Mutex<Vec<WireRequest>>>,
    network: Arc<Network>,
}

impl Server {
    fn with(replies: impl IntoIterator<Item = Reply>) -> Self {
        Self {
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            ..Self::default()
        }
    }

    fn times(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    fn sent(&self, request: usize, name: &str) -> Option<String> {
        let asked = self.asked.lock().unwrap();
        util::header_val(&asked[request].headers, name).map(str::to_owned)
    }

    fn route(&self, request: usize) -> Option<H3Route> {
        self.asked.lock().unwrap()[request].h3.clone()
    }
}

impl Transport for Server {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        self.asked.lock().unwrap().push(request);
        let reply = self.replies.lock().unwrap().pop_front();
        let answer = reply.map(|reply| RawResponse {
            status: reply.status,
            headers: reply.headers,
            body: Box::pin(futures_util::stream::iter(reply.body)),
        });
        Box::pin(std::future::ready(answer.ok_or(WireError::Silent)))
    }

    fn network(&self) -> &Arc<Network> {
        &self.network
    }
}

fn browser(server: &Server) -> FetchContext {
    browser_with(server, InMemoryHttpCache::new())
}

fn browser_with(server: &Server, cache: impl HttpCache + 'static) -> FetchContext {
    let mut cx = FetchContext::permissive().with_transport(Arc::new(server.clone()));
    cx.cache = Arc::new(cache);
    cx
}

fn from(page: &str, url: &str) -> Request {
    Request::get(url.parse().unwrap()).with_visited_page(page.parse().unwrap())
}

fn with_mode(mode: CacheMode) -> Request {
    Request {
        cache: mode,
        ..from(NEWS, PICTURE)
    }
}

fn with_header(name: &str, value: &str) -> Request {
    let mut request = from(NEWS, PICTURE);
    request.headers.push((name.to_owned(), value.to_owned()));
    request
}

async fn read(cx: &FetchContext, request: Request) -> (String, CacheState) {
    let response = fetch(request, cx).await;
    assert!(!response.is_network_error(), "no answer");
    let state = response.cache_state;
    let body = response.bytes().await.expect("a whole body");
    (String::from_utf8(body.to_vec()).expect("text"), state)
}

fn kept(body: &str) -> (String, CacheState) {
    (body.to_owned(), CacheState::Local)
}

fn new(body: &str) -> (String, CacheState) {
    (body.to_owned(), CacheState::None)
}

fn checked(body: &str) -> (String, CacheState) {
    (body.to_owned(), CacheState::Validated)
}

#[tokio::test]
async fn a_fresh_answer_is_used_again_without_asking() {
    let server = Server::with([lasting(b"one")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("one"));
    let elsewhere = from("https://www.news.example/sport", &format!("{PICTURE}#top"));
    assert_eq!(read(&cx, elsewhere).await, kept("one"));
    assert_eq!(server.times(), 1);
}

#[tokio::test]
async fn nothing_is_kept_for_a_request_that_names_no_visited_page() {
    let server = Server::with([lasting(b"one"), lasting(b"two")]);
    let cx = browser(&server);
    let url: Url = PICTURE.parse().unwrap();
    assert_eq!(read(&cx, Request::get(url.clone())).await, new("one"));
    assert_eq!(read(&cx, Request::get(url)).await, new("two"));
}

#[tokio::test]
async fn a_page_opened_by_the_person_is_kept_under_its_own_site() {
    let server = Server::with([lasting(b"page")]);
    let cx = browser(&server);
    let page: Url = NEWS.parse().unwrap();
    let mut open = Request::get(page).with_destination(Destination::Document);
    open.mode = RequestMode::Navigate;
    assert_eq!(read(&cx, open.clone()).await, new("page"));
    assert_eq!(read(&cx, open).await, kept("page"));
}

#[tokio::test]
async fn a_stale_answer_is_checked_and_used_when_the_site_says_it_is_unchanged() {
    let modified = "Wed, 01 Jul 2026 10:00:00 GMT";
    let server = Server::with([
        reply(
            200,
            &[
                ("cache-control", "max-age=0"),
                ("etag", "\"v1\""),
                ("last-modified", modified),
                ("x-told", "first"),
            ],
            b"one",
        ),
        reply(
            304,
            &[
                ("cache-control", "max-age=60"),
                ("x-told", "second"),
                ("content-length", "0"),
            ],
            b"",
        ),
    ]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, checked("one"));
    assert_eq!(server.sent(1, "if-none-match").as_deref(), Some("\"v1\""));
    assert_eq!(
        server.sent(1, "if-modified-since").as_deref(),
        Some(modified)
    );
    let third = fetch(from(NEWS, PICTURE), &cx).await;
    assert_eq!(third.status, 200);
    assert_eq!(third.cache_state, CacheState::Local);
    let told: Vec<_> = third
        .headers
        .iter()
        .filter(|(name, _)| name == "x-told" || name == "content-length")
        .collect();
    assert_eq!(told, [&("x-told".to_owned(), "second".to_owned())]);
    assert_eq!(server.times(), 2);
}

#[tokio::test]
async fn a_changed_answer_replaces_the_stale_one() {
    let server = Server::with([
        reply(
            200,
            &[("cache-control", "max-age=0"), ("etag", "\"v1\"")],
            b"one",
        ),
        lasting(b"two"),
    ]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("two"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("two"));
}

#[tokio::test]
async fn an_unchanged_answer_is_no_redirect_in_any_redirect_mode() {
    let server = Server::with([
        reply(200, &[("etag", "\"v1\"")], b"one"),
        reply(304, &[], b""),
        reply(304, &[], b""),
    ]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    for redirect in [RedirectMode::Manual, RedirectMode::Error] {
        let mut request = from(NEWS, PICTURE);
        request.redirect = redirect;
        assert_eq!(read(&cx, request).await, checked("one"), "{redirect:?}");
    }
}

#[tokio::test]
async fn a_304_nobody_asked_for_is_handed_on() {
    let server = Server::with([
        reply(200, &[("etag", "\"v1\"")], b"one"),
        reply(302, &[("location", "/moved")], b""),
        reply(304, &[], b""),
    ]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    let answer = fetch(from(NEWS, PICTURE), &cx).await;
    assert_eq!((answer.status, answer.url_list.len()), (304, 2));
    assert_eq!(server.sent(2, "if-none-match"), None);
    assert!(answer.bytes().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_redirect_and_the_page_it_leads_to_are_kept_apart() {
    let server = Server::with([
        reply(302, &[("location", "/there")], b""),
        lasting(b"there"),
        reply(
            301,
            &[("location", "/there"), ("cache-control", "max-age=300")],
            b"",
        ),
    ]);
    let cx = browser(&server);
    let here = "https://cdn.example/here";
    for (pass, asked) in [(1, 2), (2, 3), (3, 3)] {
        let answer = fetch(from(NEWS, here), &cx).await;
        assert_eq!(answer.url_list.len(), 2, "visit {pass}");
        assert_eq!(answer.bytes().await.unwrap().as_ref(), b"there");
        assert_eq!(server.times(), asked, "visit {pass}");
    }
}

#[tokio::test]
async fn no_store_is_neither_kept_nor_looked_up() {
    let server = Server::with([
        reply(200, &[("cache-control", "no-store, max-age=300")], b"one"),
        lasting(b"two"),
        lasting(b"three"),
    ]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("two"));
    assert_eq!(read(&cx, with_mode(CacheMode::NoStore)).await, new("three"));
    assert_eq!(server.sent(2, "cache-control").as_deref(), Some("no-cache"));
    assert_eq!(server.sent(2, "pragma").as_deref(), Some("no-cache"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("two"));
}

#[tokio::test]
async fn a_request_header_can_ask_for_no_store_too() {
    let server = Server::with([lasting(b"one"), lasting(b"two")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    let aside = with_header("cache-control", "no-store");
    assert_eq!(read(&cx, aside).await, new("two"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("one"));
}

#[tokio::test]
async fn two_visited_sites_fetch_the_same_picture_twice() {
    let server = Server::with([lasting(b"for news"), lasting(b"for shop")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("for news"));
    assert_eq!(read(&cx, from(SHOP, PICTURE)).await, new("for shop"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("for news"));
    assert_eq!(read(&cx, from(SHOP, PICTURE)).await, kept("for shop"));
}

#[tokio::test]
async fn a_request_that_sends_cookies_never_shares_an_answer_with_one_that_does_not() {
    let server = Server::with([lasting(b"yours"), lasting(b"anyone's")]);
    let cx = browser(&server);
    let ask = |credentials| Request {
        credentials,
        ..from(NEWS, PICTURE)
    };
    assert_eq!(read(&cx, ask(Credentials::Include)).await, new("yours"));
    assert_eq!(read(&cx, ask(Credentials::Omit)).await, new("anyone's"));
    assert_eq!(read(&cx, ask(Credentials::Include)).await, kept("yours"));
    assert_eq!(read(&cx, ask(Credentials::Omit)).await, kept("anyone's"));
}

#[tokio::test]
async fn a_framed_page_shares_nothing_with_other_requests_for_its_address() {
    let server = Server::with([lasting(b"ordinary"), lasting(b"framed")]);
    let cx = browser(&server);
    let framed = || Request {
        destination: Destination::Iframe,
        mode: RequestMode::Navigate,
        ..from(NEWS, PICTURE)
    };
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("ordinary"));
    assert_eq!(read(&cx, framed()).await, new("framed"));
    assert_eq!(read(&cx, framed()).await, kept("framed"));
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("ordinary"));
}

#[tokio::test]
async fn an_answer_that_varies_is_used_only_for_the_same_named_headers() {
    let varies = |body| {
        reply(
            200,
            &[("cache-control", "max-age=300"), ("vary", "X-Tongue")],
            body,
        )
    };
    let server = Server::with([varies(b"hello"), varies(b"bonjour")]);
    let cx = browser(&server);
    let ask = |tongue| with_header("x-tongue", tongue);
    assert_eq!(read(&cx, ask("en")).await, new("hello"));
    assert_eq!(read(&cx, ask("fr")).await, new("bonjour"));
    assert_eq!(read(&cx, ask("en")).await, kept("hello"));
    assert_eq!(read(&cx, ask("fr")).await, kept("bonjour"));
}

#[tokio::test]
async fn a_kept_answer_is_checked_again_for_who_may_read_it() {
    let server = Server::with([reply(
        200,
        &[
            ("cache-control", "max-age=300"),
            ("access-control-allow-origin", "https://news.example"),
        ],
        b"news only",
    )]);
    let cx = browser(&server);
    let ask = |origin: &str| from(NEWS, PICTURE).with_origin(Url::parse(origin).unwrap().origin());
    let first = fetch(ask("https://news.example"), &cx).await;
    assert_eq!(first.response_type, ResponseType::Cors);
    assert_eq!(first.bytes().await.unwrap().as_ref(), b"news only");
    let refused = fetch(ask("https://ads.news.example"), &cx).await;
    assert!(refused.is_network_error());
    assert_eq!(
        read(&cx, ask("https://news.example")).await,
        kept("news only")
    );
}

#[tokio::test]
async fn a_kept_answer_of_another_site_stays_unreadable() {
    let server = Server::with([lasting(b"picture")]);
    let cx = browser(&server);
    for state in [CacheState::None, CacheState::Local] {
        let mut request = from(NEWS, PICTURE).with_origin(Url::parse(NEWS).unwrap().origin());
        request.mode = RequestMode::NoCors;
        let answer = fetch(request, &cx).await;
        assert_eq!(answer.response_type, ResponseType::Opaque);
        assert_eq!((answer.status, answer.headers.len()), (0, 0));
        assert_eq!(answer.internal_status(), 200);
        assert_eq!(answer.cache_state, state);
        assert_eq!(answer.bytes().await.unwrap().as_ref(), b"picture");
    }
}

#[tokio::test]
async fn an_accepted_change_drops_what_was_kept_for_its_addresses() {
    let form = "https://news.example/form";
    let list = "https://news.example/list";
    let server = Server::with([
        lasting(b"form"),
        lasting(b"list"),
        reply(500, &[("location", "/list")], b""),
        reply(200, &[("location", "/list")], b"sent"),
        lasting(b"new form"),
        lasting(b"new list"),
    ]);
    let cx = browser(&server);
    let send = || Request {
        method: Method::Post,
        body: Some(Bytes::from_static(b"x")),
        ..from(NEWS, form)
    };
    assert_eq!(read(&cx, from(NEWS, form)).await, new("form"));
    assert_eq!(read(&cx, from(NEWS, list)).await, new("list"));
    assert_eq!(fetch(send(), &cx).await.status, 500);
    assert_eq!(read(&cx, from(NEWS, form)).await, kept("form"));
    assert_eq!(read(&cx, send()).await, new("sent"));
    assert_eq!(read(&cx, from(NEWS, form)).await, new("new form"));
    assert_eq!(read(&cx, from(NEWS, list)).await, new("new list"));
}

#[tokio::test]
async fn reload_and_no_cache_ask_again_and_keep_the_answer() {
    let checkable = |body| {
        reply(
            200,
            &[("cache-control", "max-age=300"), ("etag", "\"v\"")],
            body,
        )
    };
    let server = Server::with([checkable(b"one"), reply(304, &[], b""), checkable(b"two")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    assert_eq!(
        read(&cx, with_mode(CacheMode::NoCache)).await,
        checked("one")
    );
    assert_eq!(
        server.sent(1, "cache-control").as_deref(),
        Some("max-age=0")
    );
    assert_eq!(server.sent(1, "if-none-match").as_deref(), Some("\"v\""));
    assert_eq!(read(&cx, with_mode(CacheMode::Reload)).await, new("two"));
    assert_eq!(server.sent(2, "cache-control").as_deref(), Some("no-cache"));
    assert_eq!(server.sent(2, "if-none-match"), None);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("two"));
}

#[tokio::test]
async fn stale_answers_serve_when_the_request_accepts_them() {
    let server = Server::with([reply(200, &[("cache-control", "max-age=0")], b"old")]);
    let cx = browser(&server);
    assert!(
        fetch(with_mode(CacheMode::OnlyIfCached), &cx)
            .await
            .is_network_error()
    );
    let timeout = fetch(with_header("cache-control", "only-if-cached"), &cx).await;
    assert_eq!(timeout.status, 504);
    assert_eq!(server.times(), 0);
    assert_eq!(
        read(&cx, with_mode(CacheMode::ForceCache)).await,
        new("old")
    );
    for mode in [CacheMode::ForceCache, CacheMode::OnlyIfCached] {
        assert_eq!(read(&cx, with_mode(mode)).await, kept("old"), "{mode:?}");
    }
    assert_eq!(server.times(), 1);
}

#[tokio::test]
async fn a_request_with_its_own_conditions_bypasses_what_is_kept() {
    let server = Server::with([lasting(b"one"), reply(304, &[], b"")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, new("one"));
    let answer = fetch(with_header("if-none-match", "\"mine\""), &cx).await;
    assert_eq!(answer.status, 304);
    assert_eq!(read(&cx, from(NEWS, PICTURE)).await, kept("one"));
}
