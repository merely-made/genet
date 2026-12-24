use url::Origin;

use super::*;
use crate::request::Credentials;

fn origin_of(url: &str) -> Origin {
    url.parse::<Url>().unwrap().origin()
}

fn asked_by(page: &str, url: &str) -> Request {
    Request {
        mode: RequestMode::NoCors,
        credentials: Credentials::Include,
        ..from(page, url).with_origin(origin_of(page))
    }
}

async fn loads(page: &str, url: &str, headers: &[(&str, &str)]) -> bool {
    let server = Server::with([reply(200, headers, b"x")]);
    let request = asked_by(page, url);
    !fetch(request, &browser(&server)).await.is_network_error()
}

const POLICY: &str = "cross-origin-resource-policy";

#[tokio::test]
async fn a_file_loads_only_for_the_pages_its_policy_names() {
    for (page, url, same_origin, same_site) in [
        ("https://a.example/", "https://a.example/x", true, true),
        ("https://a.example/", "https://img.a.example/x", false, true),
        ("https://a.example/", "https://a.example:444/x", false, true),
        ("https://a.example/", "https://b.example/x", false, false),
        ("http://a.example/", "http://img.a.example/x", false, true),
        ("http://a.example/", "https://a.example/x", false, false),
        ("http://10.0.0.1/", "http://10.0.0.1:81/x", false, true),
        ("http://10.0.0.1/", "http://192.168.0.1/x", false, false),
        ("data:text/html,x", "https://a.example/x", false, false),
    ] {
        let said = [(POLICY, "same-origin")];
        assert_eq!(loads(page, url, &said).await, same_origin, "{url}");
        let said = [(POLICY, "same-site")];
        assert_eq!(loads(page, url, &said).await, same_site, "{url}");
        assert!(loads(page, url, &[(POLICY, "cross-origin")]).await);
        assert!(loads(page, url, &[]).await, "{url}");
    }
}

#[tokio::test]
async fn a_policy_that_is_not_one_of_the_three_words_says_nothing() {
    for said in ["same", "SAME-ORIGIN", "same-origin, same-origin", ""] {
        assert!(loads(NEWS, PICTURE, &[(POLICY, said)]).await, "{said}");
    }
    let twice = [(POLICY, "same-origin"), (POLICY, "same-origin")];
    assert!(loads(NEWS, PICTURE, &twice).await);
}

#[tokio::test]
async fn only_requests_without_cors_are_held_to_the_policy() {
    let own = [
        (POLICY, "same-origin"),
        ("access-control-allow-origin", "*"),
    ];
    for (mode, passes) in [
        (RequestMode::NoCors, false),
        (RequestMode::Cors, true),
        (RequestMode::Navigate, true),
    ] {
        let server = Server::with([reply(200, &own, b"x")]);
        let request = Request {
            mode,
            credentials: Credentials::Omit,
            ..from(NEWS, PICTURE).with_origin(origin_of(NEWS))
        };
        let answer = fetch(request, &browser(&server)).await;
        assert_eq!(!answer.is_network_error(), passes, "{mode:?}");
    }
}

#[tokio::test]
async fn a_redirect_is_held_to_its_own_policy() {
    let moved = |to: &str, policy: &[(&str, &str)]| {
        let mut answer = reply(302, policy, b"");
        answer.headers.push(("location".to_owned(), to.to_owned()));
        answer
    };
    let said = [(POLICY, "same-origin")];
    let there = "https://news.example/x";
    for (first, second, passes) in [
        (moved(there, &[]), reply(200, &said, b"x"), true),
        (moved(there, &said), reply(200, &[], b"x"), false),
        (moved("/other", &[]), reply(200, &said, b"x"), false),
    ] {
        let server = Server::with([first, second]);
        let answer = fetch(own(PICTURE), &browser(&server)).await;
        assert_eq!(!answer.is_network_error(), passes);
    }
}

#[tokio::test]
async fn a_kept_file_is_held_to_its_policy_again() {
    let server = Server::with([reply(
        200,
        &[("cache-control", "max-age=300"), (POLICY, "same-origin")],
        b"x",
    )]);
    let cx = browser(&server);
    let from_its_own_frame = own(PICTURE).with_origin(origin_of(PICTURE));
    assert_eq!(read(&cx, from_its_own_frame).await, new("x"));
    assert!(fetch(own(PICTURE), &cx).await.is_network_error());
    assert_eq!(server.times(), 1);
}

const CLEAR: &str = "clear-site-data";
const TODAY: &str = "https://news.example/today.json";
const STYLE: &str = "https://www.news.example/a.css";

fn own(url: &str) -> Request {
    asked_by(NEWS, url)
}

async fn filled(server: &Server) -> FetchContext {
    let cx = browser(server);
    for (url, cookie) in [
        (NEWS, "a=1"),
        (STYLE, "b=1; domain=news.example"),
        (SHOP, "c=1"),
    ] {
        cx.cookies.set_cookie(&url.parse().unwrap(), cookie);
    }
    for (request, body) in [(own(TODAY), "json"), (own(STYLE), "css")] {
        assert_eq!(read(&cx, request).await, new(body));
    }
    cx
}

fn cookies(cx: &FetchContext, url: &str) -> usize {
    let url = url.parse().unwrap();
    let held = cx.cookies.cookies_for(&url, SameSiteContext::same_site());
    held.len()
}

#[tokio::test]
async fn a_site_can_ask_for_its_data_to_be_cleared() {
    let all = Credentials::Include;
    let www = "https://www.news.example/out";
    let plain = "http://news.example/out";
    for (url, credentials, said, cookies_left, files_left) in [
        (NEWS, all, "\"cookies\"", 0, 1),
        (www, all, "\"cookies\"", 0, 1),
        (NEWS, all, "\"cache\"", 2, 0),
        (www, all, "\"cache\"", 2, 1),
        (NEWS, all, "\"*\"", 0, 0),
        (NEWS, all, "\"storage\", \"cookies\" ,\"cache\"", 0, 0),
        (NEWS, all, "cookies, cache, *", 2, 1),
        (NEWS, all, "\"storage\"", 2, 1),
        (NEWS, Credentials::Omit, "\"*\"", 2, 1),
        (plain, all, "\"*\"", 2, 1),
        (SHOP, all, "\"*\"", 2, 1),
    ] {
        let server = Server::with([lasting(b"json"), lasting(b"css")]);
        let cx = filled(&server).await;
        let asks = reply(200, &[(CLEAR, said)], b"");
        server.replies.lock().unwrap().push_back(asks);
        let request = Request {
            credentials,
            ..asked_by(if url == plain { plain } else { NEWS }, url)
        };
        assert!(!fetch(request, &cx).await.is_network_error());
        assert!(server.replies.lock().unwrap().is_empty(), "{url} {said}");
        assert_eq!(cookies(&cx, NEWS), cookies_left, "{url} {said}");
        let asked = server.times();
        server.replies.lock().unwrap().push_back(lasting(b"again"));
        fetch(own(TODAY), &cx).await;
        assert_eq!(server.times() == asked, files_left == 1, "{url} {said}");
        let shop = usize::from(url != SHOP);
        assert_eq!(cookies(&cx, SHOP), shop, "{url} {said}");
    }
}

#[tokio::test]
async fn a_cookie_that_comes_with_the_clearing_goes_too() {
    for fields in [
        [("set-cookie", "new=1"), (CLEAR, "\"cookies\"")],
        [(CLEAR, "\"cookies\""), ("set-cookie", "new=1")],
    ] {
        let server = Server::with([reply(200, &fields, b"")]);
        let cx = browser(&server);
        fetch(own(NEWS), &cx).await;
        assert_eq!(cookies(&cx, NEWS), 0);
    }
}

#[tokio::test]
async fn an_answer_that_clears_the_cache_is_not_kept_itself() {
    let clears = |status, body| {
        let fields = [
            ("cache-control", "max-age=300"),
            ("etag", "\"1\""),
            (CLEAR, "\"cache\""),
        ];
        reply(status, &fields, body)
    };
    let server = Server::with([clears(200, b"one"), lasting(b"two")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, own(TODAY)).await, new("one"));
    assert_eq!(read(&cx, own(TODAY)).await, new("two"));

    let stale = reply(200, &[("etag", "\"1\"")], b"one");
    let server = Server::with([stale, clears(304, b""), lasting(b"two")]);
    let cx = browser(&server);
    assert_eq!(read(&cx, own(TODAY)).await, new("one"));
    let mut again = own(TODAY);
    again.cache = CacheMode::NoCache;
    assert_eq!(read(&cx, again).await, checked("one"));
    assert_eq!(read(&cx, own(TODAY)).await, new("two"));
}
