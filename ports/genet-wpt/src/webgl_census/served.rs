// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! W14: keep all HTTP hops and WebSocket handshakes on the served WPT origins.

use std::collections::HashMap;
use std::sync::OnceLock;

use netfetcher::{CspChecker, FetchContext};
use url::Url;

#[derive(Clone, Debug)]
struct WptOrigins(Url);

static ORIGINS: OnceLock<WptOrigins> = OnceLock::new();

pub(super) fn configure(origin: &str) {
    let base = Url::parse(origin).expect("WPT census server URL");
    assert!(matches!(base.scheme(), "http" | "https"));
    let active = ORIGINS.get_or_init(|| WptOrigins(base.clone()));
    assert_eq!(active.0, base, "one WPT origin per census process");
}

// The network runtime is shared across threads. Install this only when the
// census connected, leaving normal WPT and disk-mode tests alone.
pub(crate) fn restrict(cx: &mut FetchContext) {
    if let Some(origins) = ORIGINS.get() {
        cx.csp = Box::new(origins.clone());
    }
}

fn belongs_to(host: &str, root: &str) -> bool {
    host == root
        || host
            .strip_suffix(root)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn literal_loopback(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

impl CspChecker for WptOrigins {
    fn allows_connect(&self, url: &Url) -> bool {
        // netfetcher asks before CORS preflight, on every redirect and on
        // the equivalent HTTP(S) URL of a WebSocket. data: never goes to wire.
        let Some(host) = url.host_str() else {
            return false;
        };
        if !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        // WPT allocates additional HTTP(S) and WS(S) ports dynamically.
        if belongs_to(host, "web-platform.test") || belongs_to(host, "not-web-platform.test") {
            return true;
        }
        let Some(base) = self.0.host_str() else {
            return false;
        };
        let server_port = url.scheme() == self.0.scheme()
            && url.port_or_known_default() == self.0.port_or_known_default();
        let secure_port = url.scheme() == "https" && url.port() == Some(8443);
        (server_port || secure_port)
            && (host == base
                || (literal_loopback(base) && literal_loopback(host))
                || (base.ends_with(".test") && belongs_to(host, base)))
    }
}

pub(super) fn page_url(document: &str, rel: &str, profile: &str) -> Url {
    static IMAGES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let images = IMAGES.get_or_init(|| {
        serde_json::from_str(include_str!("cross_origin_images.json"))
            .expect("Khronos image fixtures")
    });
    let mut url = Url::parse(document).expect("served WebGL page URL");
    url.query_pairs_mut()
        .append_pair("webglVersion", profile)
        .append_pair("quiet", "1");
    // Khronos switches to its local image only on literal loopback. Else its
    // imgUrl option is required: failure of the public URL has no fallback.
    if let Some(asset) = images.get(rel)
        && let Some(host) = url.host_str()
        && !literal_loopback(host)
    {
        let alternate = if belongs_to(host, "not-web-platform.test") {
            "web-platform.test"
        } else {
            "not-web-platform.test"
        };
        let mut image = url.join(&format!("/webgl/resources/{asset}")).unwrap();
        image.set_host(Some(alternate)).unwrap();
        url.query_pairs_mut().append_pair("imgUrl", image.as_str());
    }
    url
}

#[test]
fn only_wpt_and_configured_origins_are_authorized() {
    let origins = WptOrigins(Url::parse("http://custom.test:8123").unwrap());
    for url in [
        "http://custom.test:8123/",
        "https://www.custom.test:8443/",
        "http://www.web-platform.test:8000/",
        "https://www1.www2.not-web-platform.test:8444/",
    ] {
        assert!(origins.allows_connect(&Url::parse(url).unwrap()), "{url}");
    }
    for url in [
        "https://get.webgl.org/",
        "http://custom.test:8124/",
        "http://web-platform.test.example/",
        "http://notweb-platform.test/",
        "http://web-platform.test@outside.example/",
        "http://127.0.0.1:8123/",
    ] {
        assert!(!origins.allows_connect(&Url::parse(url).unwrap()), "{url}");
    }
}

#[test]
fn redirect_cannot_escape_the_wpt_network() {
    use netfetcher::{RawResponse, Request, Transport, TransportFuture, WireRequest};
    use std::sync::Arc;

    struct Redirect;
    impl Transport for Redirect {
        fn send(&self, request: WireRequest) -> TransportFuture<'_> {
            assert_eq!(request.url.host_str(), Some("web-platform.test"));
            Box::pin(async {
                Some(RawResponse::once(
                    302,
                    vec![("location".into(), "https://get.webgl.org/image.jpg".into())],
                    bytes::Bytes::new(),
                ))
            })
        }
    }
    let local = Url::parse("http://web-platform.test:8000/").unwrap();
    let mut cx = FetchContext::permissive().with_transport(Arc::new(Redirect));
    cx.csp = Box::new(WptOrigins(local.clone()));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for url in [
        local,
        Url::parse("https://get.webgl.org/image.jpg").unwrap(),
    ] {
        assert!(
            rt.block_on(netfetcher::fetch(Request::get(url), &cx))
                .is_network_error()
        );
    }
}

#[test]
fn local_image_preserves_cross_origin_and_the_authored_query() {
    let path = "conformance/more/functions/readPixelsBadArgs.html";
    let test = |host| page_url(&format!("http://{host}:8123/webgl/{path}?a=1"), path, "2");
    let url = test("web-platform.test");
    let query: HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(query["a"], "1");
    assert_eq!(query["quiet"], "1");
    assert_eq!(query["webglVersion"], "2");
    assert_eq!(
        query["imgUrl"],
        "http://not-web-platform.test:8123/webgl/resources/opengl_logo.jpg"
    );
    assert!(!test("localhost").as_str().contains("imgUrl"));
    assert!(!test("127.0.0.1").as_str().contains("imgUrl"));
}
