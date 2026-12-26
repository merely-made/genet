use super::*;
use crate::SameSiteContext;
use crate::context::CookieStore;
use crate::request::{Destination, Method, RedirectMode};
use crate::response::ResponseType;
use crate::transport::{RawResponse, Transport, TransportFuture, WireRequest};
use std::sync::{Arc, Mutex};
use url::Url;

struct Always {
    headers: Vec<(String, String)>,
    asked: Mutex<Vec<WireRequest>>,
}

impl Always {
    fn with(headers: &[(&str, &str)]) -> Arc<Self> {
        Arc::new(Self {
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            asked: Mutex::default(),
        })
    }
}

impl Transport for Always {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        self.asked.lock().unwrap().push(request);
        let answer = RawResponse::once(200, self.headers.clone(), bytes::Bytes::new());
        Box::pin(std::future::ready(Ok(answer)))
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
async fn a_request_asks_for_the_kinds_it_can_use() {
    let mut server = mockito::Server::new_async().await;
    let base = Url::parse(&server.url()).unwrap();
    let cx = FetchContext::permissive();
    let page = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
    for (path, destination, own, accept) in [
        ("page", Destination::Document, None, page),
        (
            "picture",
            Destination::Image,
            None,
            "image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5",
        ),
        ("style", Destination::Style, None, "text/css,*/*;q=0.1"),
        ("font", Destination::Font, None, "*/*"),
        (
            "numbers",
            Destination::Json,
            None,
            "application/json,*/*;q=0.5",
        ),
        ("notes", Destination::Text, None, "text/plain,*/*;q=0.5"),
        (
            "data",
            Destination::Document,
            Some("text/turtle"),
            "text/turtle",
        ),
    ] {
        let asked = server
            .mock("GET", format!("/{path}").as_str())
            .match_header("accept", accept)
            .create_async()
            .await;
        let mut request = Request::get(base.join(path).unwrap()).with_destination(destination);
        let own = own.map(|own| ("Accept".to_owned(), own.to_owned()));
        request.headers.extend(own);
        assert_eq!(fetch(request, &cx).await.status, 200, "{path}");
        asked.assert_async().await;
    }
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
async fn a_page_opened_by_another_site_says_so() {
    let ours = Url::parse("https://site.test/").unwrap();
    let theirs = Url::parse("https://other.test/article?x").unwrap();
    let server = Always::with(&[]);
    let cx = FetchContext::permissive().with_transport(server.clone());
    for cookie in ["strict=1; SameSite=Strict", "lax=1; SameSite=Lax"] {
        cx.cookies.set_cookie(&ours, cookie);
    }
    for (page, method) in [
        (None, Method::Get),
        (Some(&ours), Method::Post),
        (Some(&theirs), Method::Get),
        (Some(&theirs), Method::Post),
    ] {
        let mut request = Request::get(ours.clone()).with_destination(Destination::Document);
        request.mode = RequestMode::Navigate;
        request.credentials = Credentials::Include;
        request.method = method;
        request.origin = page.map(Url::origin);
        request.referrer = page.cloned();
        request.user_activation = page.is_none();
        fetch(request, &cx).await;
    }
    let asked = server.asked.lock().unwrap();
    let sent = |name: &str| -> Vec<Option<String>> {
        let one = |request: &crate::transport::WireRequest| {
            util::header_val(&request.headers, name).map(str::to_owned)
        };
        asked.iter().map(one).collect()
    };
    let some = |text: &str| Some(text.to_owned());
    let both = || some("strict=1; lax=1");
    assert_eq!(sent("cookie"), [both(), both(), some("lax=1"), None]);
    assert_eq!(
        sent("sec-fetch-site"),
        ["none", "same-origin", "cross-site", "cross-site"].map(some)
    );
    assert_eq!(sent("sec-fetch-user"), [some("?1"), None, None, None]);
    assert_eq!(
        sent("referer"),
        [
            None,
            some("https://site.test/"),
            some("https://other.test/"),
            some("https://other.test/")
        ]
    );
    assert_eq!(sent("upgrade-insecure-requests"), vec![some("1"); 4]);
}

#[tokio::test]
async fn a_link_on_a_secure_page_opens_an_insecure_one() {
    let server = Always::with(&[]);
    let cx = FetchContext::permissive().with_transport(server.clone());
    let page = Url::parse("https://site.test/").unwrap();
    for (destination, opened) in [(Destination::Document, true), (Destination::Iframe, false)] {
        let mut request = Request::get(Url::parse("http://plain.test/").unwrap())
            .with_origin(page.origin())
            .with_visited_page(page.clone())
            .with_destination(destination);
        request.mode = RequestMode::Navigate;
        let answer = fetch(request, &cx).await;
        assert_eq!(!answer.is_network_error(), opened, "{destination:?}");
    }
    let asked = server.asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert!(util::header_val(&asked[0].headers, "sec-fetch-site").is_none());
}

#[tokio::test]
async fn cookies_kept_to_their_site_stay_home_while_another_site_is_visited() {
    let mut server = mockito::Server::new_async().await;
    let base = Url::parse(&server.url()).unwrap();
    let cx = FetchContext::permissive();
    cx.cookies
        .set_cookie(&base, "id=strict; SameSite=Strict; Path=/");
    let elsewhere = Url::parse("http://elsewhere.test/").unwrap();
    for (path, page, destination, cookie) in [
        ("home", &base, Destination::Empty, true),
        ("abroad", &elsewhere, Destination::Empty, false),
        ("opened", &elsewhere, Destination::Document, true),
    ] {
        let expected = if cookie {
            mockito::Matcher::Exact("id=strict".to_owned())
        } else {
            mockito::Matcher::Missing
        };
        let mock = server
            .mock("GET", format!("/{path}").as_str())
            .match_header("cookie", expected)
            .create_async()
            .await;
        let request = Request::get(base.join(path).unwrap())
            .with_origin(base.origin())
            .with_visited_page(page.clone())
            .with_destination(destination);
        assert_eq!(fetch(request, &cx).await.status, 200, "{path}");
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn another_site_s_picture_sets_only_cookies_meant_for_other_sites() {
    let page = Url::parse("https://visited.test/").unwrap();
    let theirs = Url::parse("https://elsewhere.test/picture").unwrap();
    let ours = page.join("picture").unwrap();
    for (third_party, taken) in [(true, vec!["none=1"]), (false, vec![])] {
        let server = Always::with(&[
            ("set-cookie", "plain=1"),
            ("set-cookie", "lax=1; SameSite=Lax"),
            ("set-cookie", "none=1; SameSite=None; Secure"),
        ]);
        let mut cx = FetchContext::permissive().with_transport(server.clone());
        cx.third_party_cookies = third_party;
        for url in [&theirs, &theirs, &ours, &ours] {
            let mut request = Request::get(url.clone())
                .with_origin(page.origin())
                .with_visited_page(page.clone());
            request.mode = RequestMode::NoCors;
            request.credentials = Credentials::Include;
            fetch(request, &cx).await;
        }
        assert_eq!(
            cx.cookies
                .cookies_for(&theirs, SameSiteContext::same_site()),
            taken
        );
        let sent: Vec<Option<String>> = server
            .asked
            .lock()
            .unwrap()
            .iter()
            .map(|request| util::header_val(&request.headers, "cookie").map(str::to_owned))
            .collect();
        assert_eq!(
            sent,
            [
                None,
                third_party.then(|| "none=1".to_owned()),
                None,
                Some("plain=1; lax=1; none=1".to_owned())
            ]
        );
        let mut opened = Request::get(theirs.clone()).with_destination(Destination::Document);
        opened.mode = RequestMode::Navigate;
        opened.credentials = Credentials::Include;
        fetch(opened, &cx).await;
        assert!(
            cx.cookies
                .cookies_for(&theirs, SameSiteContext::same_site())
                .contains(&"plain=1".to_owned())
        );
    }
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
                Ok(crate::transport::RawResponse::once(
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
    request.referrer = Some(final_url.join("/page?x").unwrap());
    let response = fetch(request, &cx).await;
    assert_eq!(response.status, 200);
    assert_eq!(response.shown_referrer(), "https://parent.test/");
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
        fn forget_site(&self, _: &str) {}
        fn clear(&self) {}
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
        ..FetchContext::permissive()
    };
    let res = fetch(
        Request::get(format!("{}/c", server.url()).parse().unwrap()),
        &cx,
    )
    .await;

    assert_eq!(res.status, 200);
    assert_eq!(spy.0.lock().unwrap().as_slice(), &["id=abc".to_string()]);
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
    let mut host = genet_host_api::ResourceRequest::plain_get(format!("{}/private", server.url()));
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
    let server = Always::with(&[("access-control-allow-origin", "*")]);
    let cx = FetchContext::permissive().with_transport(server.clone());
    let mut host = genet_host_api::ResourceRequest::plain_get("http://insecure.test/data");
    host.origin = "null".into();
    for (page, blocked) in [("https://page.test/", true), ("http://page.test/", false)] {
        for (referrer, visited) in [(page, None), ("", Some(page.to_owned()))] {
            host.referrer = referrer.into();
            host.visited_page = visited;
            let request = Request::from_host(&host).unwrap();
            let refused = fetch(request, &cx).await.is_network_error();
            assert_eq!(refused, blocked, "{page}");
        }
    }
    assert_eq!(server.asked.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_frame_in_a_secure_page_gets_no_insecure_content() {
    let server = Always::with(&[("access-control-allow-origin", "*")]);
    let cx = FetchContext::permissive().with_transport(server.clone());
    let mut host = genet_host_api::ResourceRequest::plain_get("http://insecure.test/data");
    host.origin = "http://localhost:8080".into();
    for (visited, mode, blocked) in [
        ("https://page.test/", "cors", true),
        ("http://page.test/", "cors", false),
        ("https://page.test/", "navigate", false),
    ] {
        host.visited_page = Some(visited.into());
        host.mode = mode.into();
        let request = Request::from_host(&host).unwrap();
        let refused = fetch(request, &cx).await.is_network_error();
        assert_eq!(refused, blocked, "{visited} {mode}");
    }
    assert_eq!(server.asked.lock().unwrap().len(), 2);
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

#[tokio::test]
async fn a_script_of_another_site_keeps_its_status_and_headers() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/missing.js")
        .with_status(404)
        .with_header("content-type", "text/javascript;charset=windows-1252")
        .with_header("referrer-policy", "same-origin")
        .with_header("access-control-allow-origin", "*")
        .with_body("run()")
        .expect(2)
        .create_async()
        .await;

    for (mode, response_type) in [
        (crate::RequestMode::NoCors, ResponseType::Opaque),
        (crate::RequestMode::Cors, ResponseType::Cors),
    ] {
        let mut req = Request::get(format!("{}/missing.js", server.url()).parse().unwrap())
            .with_origin(origin_of("http://app.example/"))
            .with_destination(crate::Destination::Script);
        req.mode = mode;
        let res = fetch(req, &FetchContext::permissive()).await;

        assert_eq!((res.status, res.response_type), (404, response_type));
        for (name, value) in [
            ("content-type", "text/javascript;charset=windows-1252"),
            ("referrer-policy", "same-origin"),
        ] {
            assert_eq!(super::util::header_val(&res.headers, name), Some(value));
        }
    }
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

    let mut own: Url = "http://localhost:8080/a.js".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut own,
        Destination::Script,
        true,
        false,
        &cx
    ));
    assert_eq!(own.scheme(), "http", "this computer needs no upgrade");

    let mut script: Url = "http://example.org/a.js".parse().unwrap();
    assert!(resolve_mixed_content(
        &mut script,
        Destination::Script,
        true,
        false,
        &cx
    ));
    let mut xhr: Url = "http://example.org/api".parse().unwrap();
    assert!(resolve_mixed_content(
        &mut xhr,
        Destination::Empty,
        true,
        false,
        &cx
    ));

    let mut insecure: Url = "http://example.org/a.js".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut insecure,
        Destination::Script,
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
        (Destination::Empty, false),
        (Destination::Empty, true),
        (Destination::Script, true),
        (Destination::Image, false),
    ] {
        let mut url: Url = "http://example.org:8443/x".parse().unwrap();
        assert!(!resolve_mixed_content(&mut url, dest, secure, true, &cx));
        assert_eq!(url.as_str(), "https://example.org:8443/x");
    }
    let mut off: Url = "http://example.org/x".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut off,
        Destination::Empty,
        false,
        false,
        &cx
    ));
    assert_eq!(off.scheme(), "http");
    for host in ["localhost", "a.localhost", "127.0.0.1", "[::1]"] {
        let mut local: Url = format!("http://{host}/x").parse().unwrap();
        assert!(!resolve_mixed_content(
            &mut local,
            Destination::Empty,
            false,
            true,
            &cx
        ));
        assert_eq!(local.scheme(), "http", "{host}");
    }
    let mut secure: Url = "https://example.org/x".parse().unwrap();
    assert!(!resolve_mixed_content(
        &mut secure,
        Destination::Empty,
        true,
        true,
        &cx
    ));
    assert_eq!(secure.as_str(), "https://example.org/x");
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
            Ok(crate::transport::RawResponse::once(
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
    assert!(preflight.body.is_none() && preflight.h3.is_none());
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
