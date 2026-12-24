use super::mixed_content::is_same_site;
use super::*;
use crate::SameSiteContext;
use crate::cache::{InMemoryHttpCache, NoHttpCache};
use crate::context::{AllowAllCsp, CookieStore};
use crate::cookie_jar::InMemoryCookieJar;
use crate::request::{Destination, RedirectMode};
use crate::response::ResponseType;
use std::sync::{Arc, Mutex};
use url::Url;

fn caching_cx() -> FetchContext {
    FetchContext {
        cookies: Box::new(InMemoryCookieJar::new()),
        cache: std::sync::Arc::new(InMemoryHttpCache::new()),
        csp: Box::new(AllowAllCsp),
        hsts: Box::new(crate::InMemoryHsts::new()),
        preflight: Box::new(crate::InMemoryPreflightCache::new()),
        alt_svc: Box::new(crate::InMemoryAltSvc::new()),
        transport: crate::transport::default_transport(),
        redirect_limit: FetchContext::DEFAULT_REDIRECT_LIMIT,
        cache_max_body_bytes: FetchContext::DEFAULT_CACHE_MAX_BODY_BYTES,
        response_max_body_bytes: None,
    }
}

#[tokio::test]
async fn basic_get_returns_status_and_body() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/hello")
        .with_status(200)
        .with_body("hi there")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let url = format!("{}/hello", server.url());
    let res = fetch(Request::get(url.parse().unwrap()), &cx).await;

    m.assert_async().await;
    assert!(!res.is_network_error());
    assert_eq!(res.status, 200);
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"hi there");
}

#[tokio::test]
async fn cross_site_iframe_does_not_send_lax_navigation_cookie() {
    let mut server = mockito::Server::new_async().await;
    let frame = server
        .mock("GET", "/iframe")
        .match_header("cookie", mockito::Matcher::Missing)
        .match_header("origin", mockito::Matcher::Missing)
        .create_async()
        .await;
    let top_level = server
        .mock("GET", "/top")
        .match_header("cookie", "id=lax")
        .create_async()
        .await;
    let cx = FetchContext::permissive();
    let base = Url::parse(&server.url()).unwrap();
    cx.cookies.set_cookie(&base, "id=lax; SameSite=Lax; Path=/");
    let origin = Url::parse("http://parent.test/").unwrap().origin();
    for (path, destination) in [
        ("iframe", Destination::Iframe),
        ("top", Destination::Document),
    ] {
        let mut request = Request::get(base.join(path).unwrap());
        request.mode = RequestMode::Navigate;
        request.origin = Some(origin.clone());
        request.credentials = Credentials::Include;
        request.destination = destination;
        assert_eq!(fetch(request, &cx).await.status, 200, "{path} navigation");
    }
    frame.assert_async().await;
    top_level.assert_async().await;
}

#[tokio::test]
async fn cross_site_iframe_redirect_limits_cookies_on_every_hop() {
    #[derive(Default)]
    struct RedirectCookies(Mutex<Option<String>>);
    impl crate::transport::Transport for RedirectCookies {
        fn send(
            &self,
            request: crate::transport::WireRequest,
        ) -> crate::transport::TransportFuture<'_> {
            assert!(super::util::header_val(&request.headers, "origin").is_none());
            let mut headers = vec![
                ("set-cookie".into(), "lax=new; SameSite=Lax; Path=/".into()),
                (
                    "set-cookie".into(),
                    "strict=new; SameSite=Strict; Path=/".into(),
                ),
                ("set-cookie".into(), "default=new; Path=/".into()),
                (
                    "set-cookie".into(),
                    "insecure=new; SameSite=None; Path=/".into(),
                ),
                (
                    "set-cookie".into(),
                    "secure=new; SameSite=None; Secure; Path=/".into(),
                ),
            ];
            let status = if request.url.path() == "/redirect" {
                headers.push(("location".into(), "https://parent.test/target".into()));
                302
            } else {
                *self.0.lock().unwrap() =
                    super::util::header_val(&request.headers, "cookie").map(str::to_owned);
                200
            };
            Box::pin(async move {
                Some(crate::transport::RawResponse::once(
                    status,
                    headers,
                    bytes::Bytes::new(),
                ))
            })
        }
    }

    let start = Url::parse("https://foreign.test/redirect").unwrap();
    let final_url = Url::parse("https://parent.test/target").unwrap();
    let mut cx = FetchContext::permissive();
    let transport = Arc::new(RedirectCookies::default());
    cx.transport = transport.clone();
    cx.cookies
        .set_cookie(&final_url, "existing=old; SameSite=Lax; Path=/");
    let mut request = Request::get(start.clone()).with_origin(final_url.origin());
    request.mode = RequestMode::Navigate;
    request.credentials = Credentials::Include;
    request.destination = Destination::Iframe;
    let response = fetch(request, &cx).await;
    assert_eq!(response.status, 200);
    assert_eq!(response.url_list, [start.clone(), final_url.clone()]);
    assert_eq!(
        cx.cookies.cookies_for(&start, SameSiteContext::same_site()),
        ["secure=new"]
    );
    assert_eq!(
        cx.cookies
            .cookies_for(&final_url, SameSiteContext::same_site()),
        ["existing=old", "secure=new"],
    );
    assert_eq!(
        *transport.0.lock().unwrap(),
        None,
        "cross-site redirect must not restore same-site cookies"
    );
}

#[tokio::test]
async fn follows_a_redirect_and_records_the_chain() {
    let mut server = mockito::Server::new_async().await;
    let _r1 = server
        .mock("GET", "/a")
        .with_status(302)
        .with_header("location", "/b")
        .create_async()
        .await;
    let _r2 = server
        .mock("GET", "/b")
        .with_status(200)
        .with_body("arrived")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let res = fetch(
        Request::get(format!("{}/a", server.url()).parse().unwrap()),
        &cx,
    )
    .await;

    assert_eq!(res.status, 200);
    assert_eq!(res.url_list.len(), 2, "original + redirect target");
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"arrived");
}

#[tokio::test]
async fn redirect_error_mode_yields_network_error() {
    let mut server = mockito::Server::new_async().await;
    let _r = server
        .mock("GET", "/a")
        .with_status(302)
        .with_header("location", "/b")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let mut req = Request::get(format!("{}/a", server.url()).parse().unwrap());
    req.redirect = RedirectMode::Error;
    let res = fetch(req, &cx).await;

    assert!(res.is_network_error());
}

#[tokio::test]
async fn authorization_does_not_follow_a_redirect_off_its_origin() {
    let mut first = mockito::Server::new_async().await;
    let mut second = mockito::Server::new_async().await;
    let start = first
        .mock("GET", "/start")
        .match_header("authorization", "Basic secret")
        .with_status(302)
        .with_header("location", "/same")
        .create_async()
        .await;
    let same_origin = first
        .mock("GET", "/same")
        .match_header("authorization", "Basic secret")
        .with_status(302)
        .with_header("location", &format!("{}/other", second.url()))
        .create_async()
        .await;
    let cross_origin = second
        .mock("GET", "/other")
        .match_header("authorization", mockito::Matcher::Missing)
        .match_header("x-kept", "1")
        .with_status(302)
        .with_header("location", &format!("{}/back", first.url()))
        .create_async()
        .await;
    let back = first
        .mock("GET", "/back")
        .match_header("authorization", mockito::Matcher::Missing)
        .match_header("x-kept", "1")
        .create_async()
        .await;

    let mut req = Request::get(format!("{}/start", first.url()).parse().unwrap());
    req.headers = vec![
        ("Authorization".to_owned(), "Basic secret".to_owned()),
        ("x-kept".to_owned(), "1".to_owned()),
    ];
    let res = fetch(req, &FetchContext::permissive()).await;

    start.assert_async().await;
    same_origin.assert_async().await;
    cross_origin.assert_async().await;
    back.assert_async().await;
    assert_eq!(res.status, 200);
}

#[tokio::test]
async fn a_300_with_a_location_is_returned_as_is() {
    let mut server = mockito::Server::new_async().await;
    let choices = server
        .mock("GET", "/choices")
        .with_status(300)
        .with_header("location", "/b")
        .with_body("pick one")
        .expect(3)
        .create_async()
        .await;
    let unfollowed = server.mock("GET", "/b").expect(0).create_async().await;

    let url: Url = format!("{}/choices", server.url()).parse().unwrap();
    for redirect in [
        RedirectMode::Follow,
        RedirectMode::Error,
        RedirectMode::Manual,
    ] {
        let mut req = Request::get(url.clone());
        req.redirect = redirect;
        let res = fetch(req, &FetchContext::permissive()).await;
        assert_eq!(res.status, 300, "{redirect:?}");
        assert_eq!(res.url_list.len(), 1, "{redirect:?}");
        assert_eq!(res.bytes().await.unwrap().as_ref(), b"pick one");
    }
    choices.assert_async().await;
    unfollowed.assert_async().await;
}

#[tokio::test]
async fn decodes_gzip_content_encoding() {
    use std::io::Write;
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(b"compressed hello").unwrap();
    let gz = enc.finish().unwrap();

    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/gz")
        .with_status(200)
        .with_header("content-encoding", "gzip")
        .with_body(gz)
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let res = fetch(
        Request::get(format!("{}/gz", server.url()).parse().unwrap()),
        &cx,
    )
    .await;

    assert_eq!(res.bytes().await.unwrap().as_ref(), b"compressed hello");
}

#[tokio::test]
async fn records_set_cookie_through_the_jar() {
    #[derive(Clone, Default)]
    struct SpyJar(Arc<Mutex<Vec<String>>>);
    impl CookieStore for SpyJar {
        fn cookies_for(&self, _: &Url, _: SameSiteContext) -> Vec<String> {
            Vec::new()
        }
        fn set_cookie(&self, _: &Url, header: &str) {
            self.0.lock().unwrap().push(header.to_owned());
        }
    }

    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/c")
        .with_status(200)
        .with_header("set-cookie", "id=abc")
        .with_body("ok")
        .create_async()
        .await;

    let spy = SpyJar::default();
    let cx = FetchContext {
        cookies: Box::new(spy.clone()),
        cache: std::sync::Arc::new(NoHttpCache),
        csp: Box::new(AllowAllCsp),
        hsts: Box::new(crate::InMemoryHsts::new()),
        preflight: Box::new(crate::InMemoryPreflightCache::new()),
        alt_svc: Box::new(crate::InMemoryAltSvc::new()),
        transport: crate::transport::default_transport(),
        redirect_limit: FetchContext::DEFAULT_REDIRECT_LIMIT,
        cache_max_body_bytes: FetchContext::DEFAULT_CACHE_MAX_BODY_BYTES,
        response_max_body_bytes: None,
    };
    let res = fetch(
        Request::get(format!("{}/c", server.url()).parse().unwrap()),
        &cx,
    )
    .await;

    assert_eq!(res.status, 200);
    assert_eq!(spy.0.lock().unwrap().as_slice(), &["id=abc".to_string()]);
}

#[tokio::test]
async fn iframe_ignores_an_existing_ordinary_fetch_cache_entry() {
    let mut server = mockito::Server::new_async().await;
    let url = Url::parse(&format!("{}/cached", server.url())).unwrap();
    let cx = caching_cx();
    let seed = server
        .mock("GET", "/cached")
        .with_status(200)
        .with_header("cache-control", "max-age=300")
        .with_body("ordinary")
        .expect(1)
        .create_async()
        .await;
    assert_eq!(
        fetch(Request::get(url.clone()), &cx)
            .await
            .bytes()
            .await
            .unwrap()
            .as_ref(),
        b"ordinary"
    );
    seed.assert_async().await;
    seed.remove_async().await;
    let live = server
        .mock("GET", "/cached")
        .with_status(200)
        .with_body("iframe")
        .expect(1)
        .create_async()
        .await;
    let mut request = Request::get(url);
    request.destination = Destination::Iframe;
    request.mode = RequestMode::Navigate;
    assert_eq!(
        fetch(request, &cx).await.bytes().await.unwrap().as_ref(),
        b"iframe"
    );
    live.assert_async().await;
}

#[tokio::test]
async fn iframe_does_not_seed_the_ordinary_fetch_cache() {
    let mut server = mockito::Server::new_async().await;
    let url = Url::parse(&format!("{}/cached", server.url())).unwrap();
    let cx = caching_cx();
    let frame = server
        .mock("GET", "/cached")
        .with_status(200)
        .with_header("cache-control", "max-age=300")
        .with_body("iframe")
        .expect(1)
        .create_async()
        .await;
    let mut request = Request::get(url.clone());
    request.destination = Destination::Iframe;
    request.mode = RequestMode::Navigate;
    assert_eq!(
        fetch(request, &cx).await.bytes().await.unwrap().as_ref(),
        b"iframe"
    );
    frame.assert_async().await;
    frame.remove_async().await;
    let ordinary = server
        .mock("GET", "/cached")
        .with_status(200)
        .with_header("cache-control", "max-age=300")
        .with_body("ordinary")
        .expect(1)
        .create_async()
        .await;
    for _ in 0..2 {
        assert_eq!(
            fetch(Request::get(url.clone()), &cx)
                .await
                .bytes()
                .await
                .unwrap()
                .as_ref(),
            b"ordinary"
        );
    }
    ordinary.assert_async().await;
}

#[tokio::test]
async fn fresh_response_served_from_cache_without_a_second_request() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/cached")
        .with_status(200)
        .with_header("cache-control", "max-age=300")
        .with_body("v1")
        .expect(1)
        .create_async()
        .await;

    let cx = caching_cx();
    let url = format!("{}/cached", server.url());
    let r1 = fetch(Request::get(url.parse().unwrap()), &cx).await;
    assert_eq!(r1.bytes().await.unwrap().as_ref(), b"v1");
    let r2 = fetch(Request::get(url.parse().unwrap()), &cx).await;
    assert_eq!(r2.bytes().await.unwrap().as_ref(), b"v1");

    m.assert_async().await;
}

#[tokio::test]
async fn stale_entry_revalidates_via_304_and_serves_stored_body() {
    let mut server = mockito::Server::new_async().await;
    let initial = server
        .mock("GET", "/r")
        .match_header("if-none-match", mockito::Matcher::Missing)
        .with_status(200)
        .with_header("cache-control", "max-age=0")
        .with_header("etag", "\"v1\"")
        .with_body("hello")
        .expect(1)
        .create_async()
        .await;
    let revalidated = server
        .mock("GET", "/r")
        .match_header("if-none-match", "\"v1\"")
        .with_status(304)
        .expect(1)
        .create_async()
        .await;

    let cx = caching_cx();
    let url = format!("{}/r", server.url());
    let r1 = fetch(Request::get(url.parse().unwrap()), &cx).await;
    assert_eq!(r1.bytes().await.unwrap().as_ref(), b"hello");
    let r2 = fetch(Request::get(url.parse().unwrap()), &cx).await;
    assert_eq!(r2.status, 200, "304 is served as the stored 200, not a 304");
    assert_eq!(r2.bytes().await.unwrap().as_ref(), b"hello");

    initial.assert_async().await;
    revalidated.assert_async().await;
}

#[tokio::test]
async fn a_304_is_not_a_redirect_in_any_redirect_mode() {
    let mut server = mockito::Server::new_async().await;
    let _initial = server
        .mock("GET", "/r")
        .match_header("if-none-match", mockito::Matcher::Missing)
        .with_header("etag", "\"v1\"")
        .with_body("hello")
        .create_async()
        .await;
    let revalidated = server
        .mock("GET", "/r")
        .match_header("if-none-match", "\"v1\"")
        .with_status(304)
        .expect(2)
        .create_async()
        .await;

    let cx = caching_cx();
    let url: Url = format!("{}/r", server.url()).parse().unwrap();
    let _ = fetch(Request::get(url.clone()), &cx).await.bytes().await;
    for redirect in [RedirectMode::Manual, RedirectMode::Error] {
        let mut req = Request::get(url.clone());
        req.redirect = redirect;
        let res = fetch(req, &cx).await;
        assert_eq!(res.status, 200, "{redirect:?}");
        assert_eq!(res.bytes().await.unwrap().as_ref(), b"hello");
    }
    revalidated.assert_async().await;
}

#[tokio::test]
async fn a_redirected_body_is_not_cached_for_the_first_url() {
    let mut server = mockito::Server::new_async().await;
    let start = server
        .mock("GET", "/start")
        .with_status(302)
        .with_header("location", "/target")
        .expect(2)
        .create_async()
        .await;
    let _target = server
        .mock("GET", "/target")
        .with_header("cache-control", "max-age=300")
        .with_body("target")
        .create_async()
        .await;

    let cx = caching_cx();
    let url: Url = format!("{}/start", server.url()).parse().unwrap();
    for pass in 1..=2 {
        let res = fetch(Request::get(url.clone()), &cx).await;
        assert_eq!(res.url_list.len(), 2, "fetch {pass} follows the redirect");
        assert_eq!(res.bytes().await.unwrap().as_ref(), b"target");
    }
    start.assert_async().await;
}

#[tokio::test]
async fn a_304_after_a_redirect_does_not_serve_the_first_urls_entry() {
    let mut server = mockito::Server::new_async().await;
    let seed = server
        .mock("GET", "/r")
        .with_header("etag", "\"v1\"")
        .with_body("first")
        .create_async()
        .await;
    let cx = caching_cx();
    let url: Url = format!("{}/r", server.url()).parse().unwrap();
    let _ = fetch(Request::get(url.clone()), &cx).await.bytes().await;
    seed.remove_async().await;

    let _moved = server
        .mock("GET", "/r")
        .with_status(302)
        .with_header("location", "/moved")
        .create_async()
        .await;
    let _unchanged = server
        .mock("GET", "/moved")
        .with_status(304)
        .create_async()
        .await;
    let res = fetch(Request::get(url), &cx).await;
    assert_eq!(res.url_list.len(), 2);
    assert_eq!(res.status, 304);
    assert!(res.bytes().await.unwrap().is_empty());
}

#[tokio::test]
async fn no_store_response_is_not_cached() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/ns")
        .with_status(200)
        .with_header("cache-control", "no-store")
        .with_body("v1")
        .expect(2)
        .create_async()
        .await;

    let cx = caching_cx();
    let url = format!("{}/ns", server.url());
    let _ = fetch(Request::get(url.parse().unwrap()), &cx)
        .await
        .bytes()
        .await;
    let _ = fetch(Request::get(url.parse().unwrap()), &cx)
        .await
        .bytes()
        .await;

    m.assert_async().await;
}

fn origin_of(s: &str) -> url::Origin {
    Url::parse(s).unwrap().origin()
}

#[tokio::test]
async fn cross_origin_cors_pass_taints_cors() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/api")
        .with_status(200)
        .with_header("access-control-allow-origin", "http://app.example")
        .with_body("data")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let req = Request::get(format!("{}/api", server.url()).parse().unwrap())
        .with_origin(origin_of("http://app.example/"));
    let res = fetch(req, &cx).await;

    assert_eq!(res.response_type, ResponseType::Cors);
    assert!(!res.is_network_error());
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"data");
}

#[tokio::test]
async fn cross_origin_cors_without_header_is_blocked() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/api")
        .with_status(200)
        .with_body("data")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let req = Request::get(format!("{}/api", server.url()).parse().unwrap())
        .with_origin(origin_of("http://app.example/"));
    let res = fetch(req, &cx).await;

    assert!(
        res.is_network_error(),
        "cross-origin CORS with no ACAO is blocked"
    );
}

#[tokio::test]
async fn a_page_reads_nothing_by_naming_the_target_as_its_referrer() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/private")
        .with_body("secret")
        .create_async()
        .await;
    let cx = FetchContext::permissive();
    let mut host =
        genet_host_api::ResourceRequest::plain_get(format!("{}/private", server.url()));
    host.credentials = "include".into();
    for origin in ["https://page.test", "http://page.test", "null"] {
        for referrer in [String::new(), format!("{}/", server.url())] {
            host.origin = origin.into();
            host.referrer = referrer;
            let request = Request::from_host(&host).unwrap();
            assert!(fetch(request, &cx).await.is_network_error(), "{origin}");
        }
    }
    host.origin = server.url();
    host.referrer.clear();
    let own = fetch(Request::from_host(&host).unwrap(), &cx).await;
    assert_eq!(own.bytes().await.unwrap().as_ref(), b"secret");
}

#[tokio::test]
async fn a_sandboxed_secure_page_gets_no_insecure_content() {
    let mut server = mockito::Server::new_async().await;
    let data = server
        .mock("GET", "/data")
        .with_header("access-control-allow-origin", "*")
        .expect(1)
        .create_async()
        .await;
    let cx = FetchContext::permissive();
    let mut host = genet_host_api::ResourceRequest::plain_get(format!("{}/data", server.url()));
    host.origin = "null".into();
    for (page, blocked) in [("https://page.test/", true), ("http://page.test/", false)] {
        host.referrer = page.into();
        let request = Request::from_host(&host).unwrap();
        assert_eq!(fetch(request, &cx).await.is_network_error(), blocked, "{page}");
    }
    data.assert_async().await;
}

#[tokio::test]
async fn cross_origin_no_cors_is_opaque() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/img")
        .with_status(200)
        .with_body("data")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let mut req = Request::get(format!("{}/img", server.url()).parse().unwrap())
        .with_origin(origin_of("http://app.example/"));
    req.mode = crate::RequestMode::NoCors;
    let res = fetch(req, &cx).await;

    assert_eq!(res.response_type, ResponseType::Opaque);
    assert!(res.status == 0 && res.headers.is_empty());
    assert_eq!(&res.bytes().await.unwrap()[..], b"data");
}

#[test]
fn mixed_content_active_passive_split() {
    use crate::Destination;
    let cx = FetchContext::permissive();

    let mut img: Url = "http://example.org/x.png".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut img,
        Destination::Image,
        true,
        false,
        &cx
    ));
    assert_eq!(img.scheme(), "https", "passive mixed content is upgraded");

    let mut script: Url = "http://example.org/a.js".parse().unwrap();
    assert!(resolve_mixed_content(
        &mut script,
        Destination::Other,
        true,
        false,
        &cx
    ));
    let mut xhr: Url = "http://example.org/api".parse().unwrap();
    assert!(resolve_mixed_content(
        &mut xhr,
        Destination::None,
        true,
        false,
        &cx
    ));

    let mut insecure: Url = "http://example.org/a.js".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut insecure,
        Destination::Other,
        false,
        false,
        &cx
    ));
    assert_eq!(insecure.scheme(), "http");
}

#[test]
fn upgrade_insecure_requests_upgrades_every_http_url_but_loopback() {
    use crate::Destination;
    let cx = FetchContext::permissive();

    for (dest, secure) in [
        (Destination::None, false),
        (Destination::None, true),
        (Destination::Other, true),
        (Destination::Image, false),
    ] {
        let mut url: Url = "http://example.org:8443/x".parse().unwrap();
        assert!(!resolve_mixed_content(&mut url, dest, secure, true, &cx));
        assert_eq!(url.as_str(), "https://example.org:8443/x");
    }
    let mut off: Url = "http://example.org/x".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut off,
        Destination::None,
        false,
        false,
        &cx
    ));
    assert_eq!(off.scheme(), "http");
    for host in ["localhost", "a.localhost", "127.0.0.1", "[::1]"] {
        let mut local: Url = format!("http://{host}/x").parse().unwrap();
        assert!(!resolve_mixed_content(
            &mut local,
            Destination::None,
            false,
            true,
            &cx
        ));
        assert_eq!(local.scheme(), "http", "{host}");
    }
    let mut secure: Url = "https://example.org/x".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut secure,
        Destination::None,
        true,
        true,
        &cx
    ));
    assert_eq!(secure.as_str(), "https://example.org/x");
}

#[test]
fn same_site_by_public_suffix_list() {
    let target: Url = "https://api.example.org/x".parse().unwrap();
    assert!(is_same_site(
        Some(&origin_of("https://www.example.org/")),
        &target
    ));
    assert!(!is_same_site(
        Some(&origin_of("https://other.example/")),
        &target
    ));
    assert!(is_same_site(None, &target), "no initiator is same-site");

    let pages: Url = "https://alice.github.io/x".parse().unwrap();
    assert!(
        !is_same_site(Some(&origin_of("https://bob.github.io/")), &pages),
        "distinct github.io subdomains are cross-site"
    );
    assert!(is_same_site(
        Some(&origin_of("https://alice.github.io/y")),
        &pages
    ));
}

#[tokio::test]
async fn preflight_allows_then_sends_actual_request() {
    let mut server = mockito::Server::new_async().await;
    let options = server
        .mock("OPTIONS", "/x")
        .match_header("access-control-request-method", "PUT")
        .with_status(204)
        .with_header("access-control-allow-origin", "http://app.example")
        .with_header("access-control-allow-methods", "PUT")
        .with_header("access-control-max-age", "600")
        .expect(1)
        .create_async()
        .await;
    let actual = server
        .mock("PUT", "/x")
        .with_status(200)
        .with_header("access-control-allow-origin", "http://app.example")
        .with_body("done")
        .expect(1)
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let mut req = Request::get(format!("{}/x", server.url()).parse().unwrap())
        .with_origin(origin_of("http://app.example/"));
    req.method = Method::Put;
    let res = fetch(req, &cx).await;

    options.assert_async().await;
    actual.assert_async().await;
    assert_eq!(res.response_type, ResponseType::Cors);
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"done");
}

#[tokio::test]
async fn preflight_denial_blocks_without_sending_actual() {
    let mut server = mockito::Server::new_async().await;
    let options = server
        .mock("OPTIONS", "/x")
        .with_status(204)
        .with_header("access-control-allow-origin", "http://app.example")
        .with_header("access-control-allow-methods", "GET")
        .expect(1)
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let mut req = Request::get(format!("{}/x", server.url()).parse().unwrap())
        .with_origin(origin_of("http://app.example/"));
    req.method = Method::Put;
    let res = fetch(req, &cx).await;

    options.assert_async().await;
    assert!(
        res.is_network_error(),
        "preflight denial blocks the actual request"
    );
}

#[tokio::test]
async fn records_alt_svc_h3_advertisement() {
    #[derive(Clone, Default)]
    struct SpyAltSvc(Arc<Mutex<Option<u16>>>);
    impl crate::AltSvcStore for SpyAltSvc {
        fn h3_port(&self, _: &str) -> Option<u16> {
            *self.0.lock().unwrap()
        }
        fn record_h3(&self, _: &str, port: u16, _: u64) {
            *self.0.lock().unwrap() = Some(port);
        }
        fn clear(&self, _: &str) {
            *self.0.lock().unwrap() = None;
        }
    }

    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/")
        .with_status(200)
        .with_header("alt-svc", "h3=\":443\"; ma=3600")
        .with_body("ok")
        .create_async()
        .await;

    let spy = SpyAltSvc::default();
    let cx = FetchContext {
        cookies: Box::new(InMemoryCookieJar::new()),
        cache: std::sync::Arc::new(NoHttpCache),
        csp: Box::new(AllowAllCsp),
        hsts: Box::new(crate::InMemoryHsts::new()),
        preflight: Box::new(crate::InMemoryPreflightCache::new()),
        alt_svc: Box::new(spy.clone()),
        transport: crate::transport::default_transport(),
        redirect_limit: FetchContext::DEFAULT_REDIRECT_LIMIT,
        cache_max_body_bytes: FetchContext::DEFAULT_CACHE_MAX_BODY_BYTES,
        response_max_body_bytes: None,
    };
    let _ = fetch(Request::get(server.url().parse().unwrap()), &cx)
        .await
        .bytes()
        .await;

    assert_eq!(
        *spy.0.lock().unwrap(),
        Some(443),
        "h3 advertisement recorded"
    );
}

#[tokio::test]
async fn cors_response_headers_are_filtered() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/data")
        .with_status(200)
        .with_header("access-control-allow-origin", "http://app.example")
        .with_header("content-type", "application/json")
        .with_header("x-secret", "leak")
        .with_body("{}")
        .create_async()
        .await;

    let cx = FetchContext::permissive();
    let req = Request::get(format!("{}/data", server.url()).parse().unwrap())
        .with_origin(origin_of("http://app.example/"));
    let res = fetch(req, &cx).await;

    assert_eq!(res.response_type, ResponseType::Cors);
    let names: Vec<&str> = res.headers.iter().map(|(k, _)| k.as_str()).collect();
    assert!(names.contains(&"content-type"), "safelisted header kept");
    assert!(
        !names.iter().any(|n| n.eq_ignore_ascii_case("x-secret")),
        "non-exposed header filtered out"
    );
}

#[derive(Clone)]
struct SpyTransport {
    seen: Arc<Mutex<Vec<crate::transport::WireRequest>>>,
    status: u16,
    headers: Vec<(String, String)>,
}

impl crate::transport::Transport for SpyTransport {
    fn send(
        &self,
        request: crate::transport::WireRequest,
    ) -> crate::transport::TransportFuture<'_> {
        self.seen.lock().unwrap().push(request);
        let status = self.status;
        let headers = self.headers.clone();
        Box::pin(async move {
            Some(crate::transport::RawResponse::once(
                status,
                headers,
                bytes::Bytes::from_static(b"ok"),
            ))
        })
    }
}

#[tokio::test]
async fn every_hop_and_the_preflight_go_through_the_transport_seam() {
    let spy = SpyTransport {
        seen: Arc::default(),
        status: 200,
        headers: vec![
            (
                "access-control-allow-origin".to_owned(),
                "https://app.example".to_owned(),
            ),
            ("access-control-allow-methods".to_owned(), "PUT".to_owned()),
            (
                "access-control-allow-headers".to_owned(),
                "x-custom".to_owned(),
            ),
        ],
    };
    let cx = FetchContext::permissive().with_transport(Arc::new(spy.clone()));
    let mut req = Request::get("https://api.example/resource".parse().unwrap())
        .with_origin(origin_of("https://app.example/"));
    req.method = crate::request::Method::Put;
    req.headers.push(("x-custom".to_owned(), "1".to_owned()));

    let res = fetch(req, &cx).await;

    assert_eq!(res.status, 200);
    assert_eq!(res.response_type, ResponseType::Cors);
    let seen = spy.seen.lock().unwrap();
    let hops: Vec<(String, String)> = seen
        .iter()
        .map(|r| (r.method.as_str().to_owned(), r.url.to_string()))
        .collect();
    assert_eq!(
        hops,
        vec![
            (
                "OPTIONS".to_owned(),
                "https://api.example/resource".to_owned()
            ),
            ("PUT".to_owned(), "https://api.example/resource".to_owned()),
        ],
        "the preflight is a hop on the same seam as the request it guards"
    );
    let preflight = &seen[0];
    let has = |name: &str, value: &str| {
        preflight
            .headers
            .iter()
            .any(|(k, v)| k == name && v == value)
    };
    assert!(has("access-control-request-method", "PUT"));
    assert!(has("access-control-request-headers", "x-custom"));
    assert!(has("origin", "https://app.example"));
    assert!(preflight.body.is_none() && !preflight.prefer_h3);
}

#[tokio::test]
async fn a_host_named_by_its_address_is_not_remembered_as_https_only() {
    let spy = SpyTransport {
        seen: Arc::default(),
        status: 200,
        headers: vec![(
            "strict-transport-security".to_owned(),
            "max-age=3600".to_owned(),
        )],
    };
    let cx = FetchContext::permissive().with_transport(Arc::new(spy.clone()));
    for url in [
        "https://named.example/",
        "http://named.example/",
        "https://192.0.2.7/",
        "http://192.0.2.7/",
        "https://[2001:db8::7]/",
        "http://[2001:db8::7]/",
    ] {
        let _ = fetch(Request::get(url.parse().unwrap()), &cx).await;
    }
    let seen = spy.seen.lock().unwrap();
    let sent: Vec<&str> = seen.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(
        sent,
        [
            "https://named.example/",
            "https://named.example/",
            "https://192.0.2.7/",
            "http://192.0.2.7/",
            "https://[2001:db8::7]/",
            "http://[2001:db8::7]/",
        ]
    );
}

#[tokio::test]
async fn a_context_without_a_transport_is_a_network_error() {
    let cx = FetchContext::permissive().with_transport(Arc::new(crate::transport::NoTransport));
    let res = fetch(
        Request::get("http://example.invalid/".parse().unwrap()),
        &cx,
    )
    .await;
    assert!(res.is_network_error());
}

#[tokio::test]
async fn the_cache_body_cap_is_the_contexts_policy() {
    use crate::cache::HttpCache;

    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/five")
        .with_status(200)
        .with_header("cache-control", "max-age=60")
        .with_body("hello")
        .create_async()
        .await;
    let url: Url = format!("{}/five", server.url()).parse().unwrap();
    let key = crate::cache::cache_key("GET", &url);

    for (cap, stored) in [(4u64, false), (5, true)] {
        let cache = Arc::new(InMemoryHttpCache::new());
        let mut cx = caching_cx().with_cache_max_body_bytes(cap);
        cx.cache = cache.clone();
        let _ = fetch(Request::get(url.clone()), &cx).await.bytes().await;
        assert_eq!(
            cache.get(&key).is_some(),
            stored,
            "a five-byte body against a cap of {cap}"
        );
    }
}

#[derive(Clone)]
struct FixedBodyTransport {
    headers: Vec<(String, String)>,
    chunks: Vec<bytes::Bytes>,
}

impl crate::transport::Transport for FixedBodyTransport {
    fn send(
        &self,
        _request: crate::transport::WireRequest,
    ) -> crate::transport::TransportFuture<'_> {
        let headers = self.headers.clone();
        let chunks = self.chunks.clone();
        Box::pin(async move {
            Some(crate::transport::RawResponse {
                status: 200,
                headers,
                body: Box::pin(futures_util::stream::iter(
                    chunks.into_iter().map(Ok::<_, std::io::Error>),
                )),
            })
        })
    }
}

#[tokio::test]
async fn unknown_length_body_obeys_decoded_cache_cap() {
    use crate::cache::HttpCache;

    let url: Url = "http://example.test/chunked".parse().unwrap();
    let key = crate::cache::cache_key("GET", &url);
    let transport = Arc::new(FixedBodyTransport {
        headers: vec![("cache-control".to_owned(), "max-age=60".to_owned())],
        chunks: vec![
            bytes::Bytes::from_static(b"he"),
            bytes::Bytes::from_static(b"llo"),
        ],
    });

    for (cap, stored) in [(0u64, false), (4, false), (5, true)] {
        let cache = Arc::new(InMemoryHttpCache::new());
        let mut cx = caching_cx()
            .with_transport(transport.clone())
            .with_cache_max_body_bytes(cap);
        cx.cache = cache.clone();
        let body = fetch(Request::get(url.clone()), &cx)
            .await
            .bytes()
            .await
            .unwrap();
        assert_eq!(body.as_ref(), b"hello", "the full body reaches the caller");
        assert_eq!(cache.get(&key).is_some(), stored, "cap {cap}");
    }

    let cache = Arc::new(InMemoryHttpCache::new());
    let mut cx = caching_cx()
        .with_transport(Arc::new(FixedBodyTransport {
            headers: vec![("cache-control".to_owned(), "max-age=60".to_owned())],
            chunks: vec![],
        }))
        .with_cache_max_body_bytes(0);
    cx.cache = cache.clone();
    assert!(
        fetch(Request::get(url), &cx)
            .await
            .bytes()
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(cache.get(&key).unwrap().body.len(), 0);
}

#[tokio::test]
async fn compressed_body_obeys_decoded_cache_cap() {
    use crate::cache::HttpCache;
    use std::io::Write;

    let decoded = vec![b'a'; 4096];
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&decoded).unwrap();
    let encoded = encoder.finish().unwrap();
    let cap = 128u64;
    assert!((encoded.len() as u64) < cap, "wire body must fit the cap");

    let transport = Arc::new(FixedBodyTransport {
        headers: vec![
            ("cache-control".to_owned(), "max-age=60".to_owned()),
            ("content-encoding".to_owned(), "gzip".to_owned()),
            ("content-length".to_owned(), encoded.len().to_string()),
        ],
        chunks: vec![bytes::Bytes::from(encoded)],
    });
    let cache = Arc::new(InMemoryHttpCache::new());
    let mut cx = caching_cx()
        .with_transport(transport)
        .with_cache_max_body_bytes(cap);
    cx.cache = cache.clone();
    let url: Url = "http://example.test/compressed".parse().unwrap();
    let key = crate::cache::cache_key("GET", &url);

    let body = fetch(Request::get(url), &cx).await.bytes().await.unwrap();
    assert_eq!(body.as_ref(), decoded.as_slice());
    assert!(cache.get(&key).is_none(), "decoded expansion is not cached");
}

#[tokio::test]
async fn cache_overflow_releases_buffer_and_keeps_streaming() {
    use crate::cache::HttpCache;
    use futures_util::StreamExt;

    let cache = Arc::new(InMemoryHttpCache::new());
    let mut body = super::cache_phase::CachingBody {
        inner: Box::pin(futures_util::stream::iter(
            [
                bytes::Bytes::from_static(b"ab"),
                bytes::Bytes::from_static(b"cde"),
                bytes::Bytes::from_static(b"f"),
            ]
            .into_iter()
            .map(Ok::<_, std::io::Error>),
        )),
        acc: bytes::BytesMut::new(),
        max_body_bytes: 4,
        cache: cache.clone(),
        key: "test".to_owned(),
        status: 200,
        headers: vec![],
        stored_at: std::time::SystemTime::now(),
        poisoned: false,
        done: false,
    };

    assert_eq!(body.next().await.unwrap().unwrap().as_ref(), b"ab");
    assert_eq!(&body.acc[..], b"ab");
    assert_eq!(body.next().await.unwrap().unwrap().as_ref(), b"cde");
    assert!(body.acc.is_empty());
    assert_eq!(body.acc.capacity(), 0, "overflow releases cached bytes");
    assert_eq!(body.next().await.unwrap().unwrap().as_ref(), b"f");
    assert!(body.next().await.is_none());
    assert!(cache.get("test").is_none());
}

#[tokio::test]
async fn cache_stream_error_releases_partial_buffer_without_storing() {
    use crate::cache::HttpCache;
    use futures_util::StreamExt;
    use std::io::{Error, ErrorKind};

    let cache = Arc::new(InMemoryHttpCache::new());
    let mut body = super::cache_phase::CachingBody {
        inner: Box::pin(futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(b"partial")),
            Err(Error::new(ErrorKind::InvalidData, "broken decode")),
            Ok(bytes::Bytes::from_static(b"unreachable")),
        ])),
        acc: bytes::BytesMut::new(),
        max_body_bytes: 1024,
        cache: cache.clone(),
        key: "error-test".to_owned(),
        status: 200,
        headers: vec![],
        stored_at: std::time::SystemTime::now(),
        poisoned: false,
        done: false,
    };

    assert_eq!(body.next().await.unwrap().unwrap().as_ref(), b"partial");
    assert!(body.acc.capacity() > 0);
    let error = body.next().await.unwrap().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    assert_eq!(error.to_string(), "broken decode");
    assert_eq!(body.acc.capacity(), 0, "partial cache bytes are released");
    assert!(body.next().await.is_none());
    assert!(body.next().await.is_none());
    assert!(cache.get("error-test").is_none());
}
