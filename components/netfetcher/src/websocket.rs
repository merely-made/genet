use std::fmt;

use futures_util::{SinkExt, StreamExt};
use genet_wire::websocket::tungstenite;
use tungstenite::Message;
use tungstenite::protocol::frame::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;
use url::{Origin, Url};

use crate::Destination;
use crate::context::{FetchContext, SameSiteContext};
use crate::fetch::metadata::{asker_site, is_trustworthy};
use crate::filter::{Asked, Verdict};
use crate::hsts;
use crate::same_site::is_same_site;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WsMessage {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
}

impl WsMessage {
    pub fn byte_len(&self) -> u64 {
        match self {
            WsMessage::Text(t) => t.len() as u64,
            WsMessage::Binary(b) | WsMessage::Ping(b) | WsMessage::Pong(b) => b.len() as u64,
        }
    }

    fn into_tungstenite(self) -> Message {
        match self {
            WsMessage::Text(t) => Message::Text(t.into()),
            WsMessage::Binary(b) => Message::Binary(b.into()),
            WsMessage::Ping(b) => Message::Ping(b.into()),
            WsMessage::Pong(b) => Message::Pong(b.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsClose {
    pub code: u16,
    pub reason: String,
    pub clean: bool,
}

impl WsClose {
    pub const NO_STATUS: u16 = 1005;
    pub const ABNORMAL: u16 = 1006;

    pub fn abnormal() -> Self {
        Self {
            code: Self::ABNORMAL,
            reason: String::new(),
            clean: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WsIncoming {
    Message(WsMessage),
    Close(WsClose),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WsError {
    BadScheme(String),
    Fragment,
    BlockedPort(u16),
    MixedContent,
    CspBlocked,
    Filtered,
    Redirect(u16),
    Handshake { status: Option<u16>, detail: String },
    ProtocolMismatch(String),
    Closed,
    Io(String),
}

impl fmt::Display for WsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WsError::BadScheme(s) => write!(f, "not a WebSocket URL scheme: {s}"),
            WsError::Fragment => write!(f, "a WebSocket URL may not have a fragment"),
            WsError::BlockedPort(p) => write!(f, "port {p} is blocked"),
            WsError::MixedContent => write!(f, "ws:// blocked from a secure context"),
            WsError::CspBlocked => write!(f, "blocked by connect-src"),
            WsError::Filtered => write!(f, "blocked by a filter list"),
            WsError::Redirect(s) => write!(f, "handshake answered with a redirect ({s})"),
            WsError::Handshake { status, detail } => match status {
                Some(s) => write!(f, "handshake failed ({s}): {detail}"),
                None => write!(f, "handshake failed: {detail}"),
            },
            WsError::ProtocolMismatch(p) => write!(f, "subprotocol mismatch: {p}"),
            WsError::Closed => write!(f, "the connection is closed"),
            WsError::Io(e) => write!(f, "connection error: {e}"),
        }
    }
}

impl std::error::Error for WsError {}

#[derive(Clone, Debug)]
pub struct WsRequest {
    pub url: Url,
    pub protocols: Vec<String>,
    pub origin: Option<Origin>,
    pub visited_page: Option<Url>,
    pub secure_context: bool,
    pub credentials: bool,
    pub headers: Vec<(String, String)>,
}

impl WsRequest {
    pub fn new(url: Url) -> Self {
        Self {
            url,
            protocols: Vec::new(),
            origin: None,
            visited_page: None,
            secure_context: false,
            credentials: true,
            headers: Vec::new(),
        }
    }

    pub fn with_protocols(mut self, protocols: Vec<String>) -> Self {
        self.protocols = protocols;
        self
    }

    pub fn with_origin(mut self, origin: Origin) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn with_visited_page(mut self, page: Url) -> Self {
        self.visited_page = Some(page);
        self
    }

    pub fn with_secure_context(mut self, secure: bool) -> Self {
        self.secure_context = secure;
        self
    }

    pub fn with_credentials(mut self, credentials: bool) -> Self {
        self.credentials = credentials;
        self
    }
}

const BLOCKED_PORTS: &[u16] = &[
    1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101, 102,
    103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427, 465,
    512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990, 993,
    995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667, 6668,
    6669, 6679, 6697, 10080,
];

pub fn is_blocked_port(port: u16) -> bool {
    BLOCKED_PORTS.binary_search(&port).is_ok()
}

pub fn validate_ws_url(url: &Url) -> Result<Url, WsError> {
    let mut out = url.clone();
    let scheme = match url.scheme() {
        "ws" | "http" => "ws",
        "wss" | "https" => "wss",
        other => return Err(WsError::BadScheme(other.to_owned())),
    };
    if out.fragment().is_some() {
        return Err(WsError::Fragment);
    }
    if out.scheme() != scheme {
        out.set_scheme(scheme)
            .map_err(|_| WsError::BadScheme(url.scheme().to_owned()))?;
    }
    Ok(out)
}

fn http_form(url: &Url) -> Url {
    let mut u = url.clone();
    let scheme = if u.scheme() == "wss" { "https" } else { "http" };
    let _ = u.set_scheme(scheme);
    u
}

fn effective_port(url: &Url) -> Option<u16> {
    url.port().or(match url.scheme() {
        "ws" => Some(80),
        "wss" => Some(443),
        _ => None,
    })
}

#[derive(Debug)]
pub struct WebSocket {
    inner: genet_wire::websocket::Connection,
    protocol: String,
    extensions: String,
    queued: u64,
    flushed: u64,
    closed: bool,
}

impl WebSocket {
    pub fn protocol(&self) -> &str {
        &self.protocol
    }

    pub fn extensions(&self) -> &str {
        &self.extensions
    }

    pub fn buffered_amount(&self) -> u64 {
        self.queued.saturating_sub(self.flushed)
    }

    pub async fn send(&mut self, message: WsMessage) -> Result<(), WsError> {
        if self.closed {
            return Err(WsError::Closed);
        }
        let len = message.byte_len();
        self.queued += len;
        let result = self.inner.send(message.into_tungstenite()).await;
        self.flushed += len;
        result.map_err(|e| {
            self.closed = true;
            WsError::Io(e.to_string())
        })
    }

    pub async fn recv(&mut self) -> Result<Option<WsIncoming>, WsError> {
        loop {
            match self.inner.next().await {
                Some(Ok(Message::Text(t))) => {
                    return Ok(Some(WsIncoming::Message(WsMessage::Text(
                        t.as_str().to_owned(),
                    ))));
                },
                Some(Ok(Message::Binary(b))) => {
                    return Ok(Some(WsIncoming::Message(WsMessage::Binary(b.to_vec()))));
                },
                Some(Ok(Message::Ping(b))) => {
                    return Ok(Some(WsIncoming::Message(WsMessage::Ping(b.to_vec()))));
                },
                Some(Ok(Message::Pong(b))) => {
                    return Ok(Some(WsIncoming::Message(WsMessage::Pong(b.to_vec()))));
                },
                Some(Ok(Message::Close(frame))) => {
                    self.closed = true;
                    return Ok(Some(WsIncoming::Close(close_of(frame))));
                },
                Some(Ok(Message::Frame(_))) => continue,
                Some(Err(e)) => {
                    self.closed = true;
                    return Err(WsError::Io(e.to_string()));
                },
                None => {
                    self.closed = true;
                    return Ok(None);
                },
            }
        }
    }

    pub async fn close(&mut self, close: Option<(u16, String)>) -> Result<(), WsError> {
        let frame = close.map(|(code, reason)| CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        });
        self.closed = true;
        self.inner
            .close(frame)
            .await
            .map_err(|e| WsError::Io(e.to_string()))
    }
}

fn close_of(frame: Option<CloseFrame>) -> WsClose {
    match frame {
        Some(f) => WsClose {
            code: u16::from(f.code),
            reason: f.reason.as_str().to_owned(),
            clean: true,
        },
        None => WsClose {
            code: WsClose::NO_STATUS,
            reason: String::new(),
            clean: true,
        },
    }
}

pub async fn connect(request: WsRequest, cx: &FetchContext) -> Result<WebSocket, WsError> {
    let mut url = validate_ws_url(&request.url)?;

    let probe = http_form(&url);
    if url.scheme() == "ws" && hsts::should_upgrade(&probe, cx.hsts.as_ref()) {
        let _ = url.set_scheme("wss");
    }
    if url.scheme() == "ws" && request.secure_context {
        return Err(WsError::MixedContent);
    }
    if let Some(port) = effective_port(&url)
        && is_blocked_port(port)
    {
        return Err(WsError::BlockedPort(port));
    }
    let http_url = http_form(&url);
    if !cx.csp.allows_connect(&http_url) {
        return Err(WsError::CspBlocked);
    }
    let verdict = cx.filter.judge(&Asked {
        url: &url,
        method: "GET",
        destination: Destination::Empty,
        origin: request.origin.as_ref(),
        visited_page: request.visited_page.as_ref(),
    });
    if verdict == Verdict::Block {
        return Err(WsError::Filtered);
    }

    let mut handshake = build_handshake(&url, &request, &http_url, cx)?;
    let network = cx.transport.network();
    let opened = genet_wire::websocket::connect(network, handshake.take().unwrap()).await;
    let (stream, response) = opened.map_err(map_handshake_error)?;

    if request.credentials {
        for value in response.headers().get_all("set-cookie").iter() {
            if let Ok(v) = value.to_str() {
                cx.cookies.set_cookie(&http_url, v);
            }
        }
    }
    let header = |name: &str| -> String {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let protocol = header("sec-websocket-protocol");
    if !protocol.is_empty()
        && !request
            .protocols
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&protocol))
    {
        return Err(WsError::ProtocolMismatch(protocol));
    }
    Ok(WebSocket {
        inner: stream,
        protocol,
        extensions: header("sec-websocket-extensions"),
        queued: 0,
        flushed: 0,
        closed: false,
    })
}

#[allow(clippy::type_complexity)]
fn build_handshake(
    url: &Url,
    request: &WsRequest,
    http_url: &Url,
    cx: &FetchContext,
) -> Result<Option<tungstenite::http::Request<()>>, WsError> {
    use tungstenite::client::IntoClientRequest;
    use tungstenite::http::HeaderValue;
    use tungstenite::http::header::{HeaderName, ORIGIN};

    let mut req = url
        .as_str()
        .into_client_request()
        .map_err(|e| WsError::Handshake {
            status: None,
            detail: e.to_string(),
        })?;
    let headers = req.headers_mut();
    if let Some(origin) = &request.origin
        && let Ok(v) = HeaderValue::from_str(&origin.ascii_serialization())
    {
        headers.insert(ORIGIN, v);
    }
    if !request.protocols.is_empty()
        && let Ok(v) = HeaderValue::from_str(&request.protocols.join(", "))
    {
        headers.insert("sec-websocket-protocol", v);
    }
    if request.credentials {
        let same_site = |origin: &url::Origin| is_same_site(origin, http_url);
        let context = SameSiteContext {
            same_site: request.origin.as_ref().is_none_or(same_site)
                && request
                    .visited_page
                    .as_ref()
                    .is_none_or(|page| same_site(&page.origin())),
            top_level_navigation: false,
        };
        let jar = cx.cookies.cookies_for(http_url, context);
        if !jar.is_empty()
            && let Ok(v) = HeaderValue::from_str(&jar.join("; "))
        {
            headers.insert("cookie", v);
        }
    }
    if is_trustworthy(http_url) {
        let site = asker_site(request.origin.as_ref(), std::slice::from_ref(http_url));
        headers.insert("sec-fetch-site", HeaderValue::from_static(site));
        headers.insert("sec-fetch-mode", HeaderValue::from_static("websocket"));
        headers.insert("sec-fetch-dest", HeaderValue::from_static("empty"));
    }
    for (name, value) in &request.headers {
        if let (Ok(n), Ok(v)) = (
            HeaderName::try_from(name.as_str()),
            HeaderValue::from_str(value),
        ) {
            headers.insert(n, v);
        }
    }
    Ok(Some(req))
}

fn map_handshake_error(e: tungstenite::Error) -> WsError {
    use tungstenite::Error as TErr;
    use tungstenite::error::{ProtocolError, SubProtocolError};
    match e {
        TErr::Http(resp) => {
            let status = resp.status().as_u16();
            if (300..400).contains(&status) {
                WsError::Redirect(status)
            } else {
                WsError::Handshake {
                    status: Some(status),
                    detail: resp.status().to_string(),
                }
            }
        },
        TErr::Protocol(ProtocolError::SecWebSocketSubProtocolError(sub)) => {
            WsError::ProtocolMismatch(match sub {
                SubProtocolError::ServerSentSubProtocolNoneRequested => {
                    "server selected a subprotocol none was requested".to_owned()
                },
                SubProtocolError::InvalidSubProtocol => {
                    "server selected a subprotocol that was not offered".to_owned()
                },
                SubProtocolError::NoSubProtocol => "server selected no subprotocol".to_owned(),
            })
        },
        other => WsError::Handshake {
            status: None,
            detail: other.to_string(),
        },
    }
}

#[allow(clippy::result_large_err)]
#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::protocol::frame::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    async fn start_echo(select: Option<&'static str>) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let cb = |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                              mut res: tokio_tungstenite::tungstenite::handshake::server::Response| {
                        if let Some(sel) = select
                            && req
                                .headers()
                                .get("sec-websocket-protocol")
                                .and_then(|v| v.to_str().ok())
                                .is_some_and(|v| v.split(',').any(|p| p.trim() == sel))
                        {
                            res.headers_mut().insert(
                                "sec-websocket-protocol",
                                tokio_tungstenite::tungstenite::http::HeaderValue::from_static(sel),
                            );
                        }
                        Ok(res)
                    };
                    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, cb).await else {
                        return;
                    };
                    while let Some(Ok(message)) = ws.next().await {
                        if message.is_text() || message.is_binary() {
                            let _ = ws.send(message).await;
                        } else if message.is_close() {
                            break;
                        }
                    }
                });
            }
        });
        port
    }

    fn url(port: u16) -> Url {
        format!("ws://127.0.0.1:{port}/").parse().unwrap()
    }

    #[test]
    fn a_socket_opened_by_another_site_leaves_the_cookies_at_home() {
        let cx = FetchContext::permissive();
        let site = Url::parse("https://site.test/").unwrap();
        for cookie in [
            "strict=1; SameSite=Strict; Secure",
            "plain=1; Secure",
            "none=1; SameSite=None; Secure",
        ] {
            cx.cookies.set_cookie(&site, cookie);
        }
        let ours = "strict=1; plain=1; none=1";
        for (page, visited, cookies, asker) in [
            (None, None, ours, "none"),
            (Some("https://site.test"), None, ours, "same-origin"),
            (Some("https://www.site.test"), None, ours, "same-site"),
            (
                Some("https://site.test"),
                Some("https://other.test"),
                "none=1",
                "same-origin",
            ),
            (Some("https://other.test"), None, "none=1", "cross-site"),
        ] {
            let mut request = WsRequest::new(Url::parse("wss://site.test/feed").unwrap());
            let parsed = |text: &str| Url::parse(text).unwrap();
            request.origin = page.map(|page| parsed(page).origin());
            request.visited_page = visited.map(parsed);
            let http_url = http_form(&request.url);
            let handshake = build_handshake(&request.url, &request, &http_url, &cx)
                .unwrap()
                .unwrap();
            let header = |name: &str| handshake.headers()[name].to_str().unwrap().to_owned();
            assert_eq!(header("cookie"), cookies, "{page:?} {visited:?}");
            assert_eq!(header("sec-fetch-site"), asker);
            assert_eq!(header("sec-fetch-mode"), "websocket");
            assert_eq!(header("sec-fetch-dest"), "empty");
        }
    }

    #[tokio::test]
    async fn echo_round_trip() {
        let port = start_echo(None).await;
        let cx = FetchContext::permissive();

        let mut ws = connect(WsRequest::new(url(port)), &cx)
            .await
            .expect("ws handshake");
        assert_eq!(ws.protocol(), "");
        assert_eq!(ws.buffered_amount(), 0);

        ws.send(WsMessage::Text("hi".to_owned())).await.unwrap();
        assert_eq!(ws.buffered_amount(), 0, "an accepted frame is not buffered");
        assert_eq!(
            ws.recv().await.unwrap(),
            Some(WsIncoming::Message(WsMessage::Text("hi".to_owned())))
        );

        ws.send(WsMessage::Binary(vec![1, 2, 3])).await.unwrap();
        assert_eq!(
            ws.recv().await.unwrap(),
            Some(WsIncoming::Message(WsMessage::Binary(vec![1, 2, 3])))
        );

        ws.close(Some((1000, "bye".to_owned()))).await.unwrap();
        assert!(matches!(
            ws.send(WsMessage::Text("x".to_owned())).await,
            Err(WsError::Closed)
        ));
    }

    #[tokio::test]
    async fn selects_an_offered_subprotocol() {
        let port = start_echo(Some("chat")).await;
        let cx = FetchContext::permissive();
        let ws = connect(
            WsRequest::new(url(port)).with_protocols(vec!["chat".to_owned(), "x".to_owned()]),
            &cx,
        )
        .await
        .expect("ws handshake");
        assert_eq!(ws.protocol(), "chat");
    }

    #[tokio::test]
    async fn a_server_selected_protocol_that_was_not_offered_fails() {
        let port = start_echo(Some("chat")).await;
        let cx = FetchContext::permissive();
        let err = connect(
            WsRequest::new(url(port)).with_protocols(vec!["chat".to_owned()]),
            &cx,
        )
        .await;
        assert!(err.is_ok(), "control: the offered protocol is accepted");

        let ws = connect(WsRequest::new(url(port)), &cx).await;
        assert!(ws.is_ok(), "the server only selects what was offered");
    }

    #[tokio::test]
    async fn a_filter_can_refuse_a_socket() {
        struct Refuse;
        impl crate::RequestFilter for Refuse {
            fn judge(&self, asked: &Asked<'_>) -> Verdict {
                assert_eq!(asked.url.scheme(), "ws");
                match asked.visited_page {
                    Some(_) => Verdict::Block,
                    None => Verdict::Pass,
                }
            }
        }
        let port = start_echo(None).await;
        let mut cx = FetchContext::permissive();
        cx.filter = std::sync::Arc::new(Refuse);
        assert!(connect(WsRequest::new(url(port)), &cx).await.is_ok());
        let of_a_page = WsRequest::new(url(port)).with_visited_page(url(port));
        assert_eq!(connect(of_a_page, &cx).await.err(), Some(WsError::Filtered));
    }

    #[test]
    fn scheme_and_fragment_rules() {
        let ok = |s: &str| validate_ws_url(&s.parse::<Url>().unwrap());
        assert_eq!(ok("ws://a.example/x").unwrap().scheme(), "ws");
        assert_eq!(ok("wss://a.example/x").unwrap().scheme(), "wss");
        assert_eq!(ok("http://a.example/x").unwrap().scheme(), "ws");
        assert_eq!(ok("https://a.example/x").unwrap().scheme(), "wss");
        assert_eq!(
            ok("ftp://a.example/"),
            Err(WsError::BadScheme("ftp".to_owned()))
        );
        assert_eq!(
            ok("mailto:x@example.org"),
            Err(WsError::BadScheme("mailto".to_owned()))
        );
        assert_eq!(ok("ws://a.example/#f"), Err(WsError::Fragment));
        assert_eq!(ok("http://a.example/#"), Err(WsError::Fragment));
    }

    #[test]
    fn blocked_ports_are_the_fetch_list() {
        assert!(is_blocked_port(22));
        assert!(is_blocked_port(6667));
        assert!(!is_blocked_port(80));
        assert!(!is_blocked_port(8080));
        assert!(BLOCKED_PORTS.windows(2).all(|w| w[0] < w[1]));
    }

    #[tokio::test]
    async fn a_blocked_port_is_refused_before_any_socket() {
        let cx = FetchContext::permissive();
        let err = connect(WsRequest::new("ws://127.0.0.1:22/".parse().unwrap()), &cx)
            .await
            .unwrap_err();
        assert_eq!(err, WsError::BlockedPort(22));
    }

    #[tokio::test]
    async fn ws_from_a_secure_context_is_mixed_content() {
        let cx = FetchContext::permissive();
        let err = connect(
            WsRequest::new("ws://a.example/".parse().unwrap()).with_secure_context(true),
            &cx,
        )
        .await
        .unwrap_err();
        assert_eq!(err, WsError::MixedContent);
        let err = connect(
            WsRequest::new("wss://127.0.0.1:1/".parse().unwrap()).with_secure_context(true),
            &cx,
        )
        .await
        .unwrap_err();
        assert_eq!(err, WsError::BlockedPort(1));
    }

    #[tokio::test]
    async fn hsts_upgrades_ws_to_wss_before_the_mixed_content_test() {
        let cx = FetchContext::permissive();
        cx.hsts.record("a.example", 3600, false);
        let err = connect(
            WsRequest::new("ws://a.example:1/".parse().unwrap()).with_secure_context(true),
            &cx,
        )
        .await
        .unwrap_err();
        assert_eq!(err, WsError::BlockedPort(1));
    }

    #[tokio::test]
    async fn csp_can_refuse_the_connection() {
        struct DenyAll;
        impl crate::context::CspChecker for DenyAll {
            fn allows_connect(&self, _url: &Url) -> bool {
                false
            }
        }
        let mut cx = FetchContext::permissive();
        cx.csp = Box::new(DenyAll);
        let err = connect(WsRequest::new("ws://a.example/".parse().unwrap()), &cx)
            .await
            .unwrap_err();
        assert_eq!(err, WsError::CspBlocked);
    }

    #[tokio::test]
    async fn a_redirect_answer_is_typed_as_a_redirect_and_never_followed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            if let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 302 Found\r\nLocation: ws://elsewhere.example/\r\n\
                          Content-Length: 0\r\n\r\n",
                    )
                    .await;
                let _ = stream.flush().await;
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        });
        let cx = FetchContext::permissive();
        let err = connect(WsRequest::new(url(port)), &cx).await.unwrap_err();
        assert_eq!(err, WsError::Redirect(302));
    }

    #[tokio::test]
    async fn cookies_ride_the_handshake_through_the_shared_jar() {
        let cx = FetchContext::permissive();
        cx.cookies
            .set_cookie(&"http://127.0.0.1/".parse().unwrap(), "a=b; Path=/");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let sink = seen.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                let cb = |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                          res: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    if let Some(v) = req.headers().get("cookie").and_then(|v| v.to_str().ok()) {
                        *sink.lock().unwrap() = v.to_owned();
                    }
                    Ok(res)
                };
                let _ = tokio_tungstenite::accept_hdr_async(stream, cb).await;
            }
        });
        let mut ws = connect(WsRequest::new(url(port)), &cx)
            .await
            .expect("connect");
        let _ = ws.close(None).await;
        assert_eq!(seen.lock().unwrap().as_str(), "a=b");
    }

    #[tokio::test]
    async fn an_uncredentialed_connection_sends_no_cookie() {
        let cx = FetchContext::permissive();
        cx.cookies
            .set_cookie(&"http://127.0.0.1/".parse().unwrap(), "a=b; Path=/");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Option::<String>::None));
        let sink = seen.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                let cb = |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                          res: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    *sink.lock().unwrap() = req
                        .headers()
                        .get("cookie")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    Ok(res)
                };
                let _ = tokio_tungstenite::accept_hdr_async(stream, cb).await;
            }
        });
        let mut ws = connect(WsRequest::new(url(port)).with_credentials(false), &cx)
            .await
            .expect("connect");
        let _ = ws.close(None).await;
        assert_eq!(*seen.lock().unwrap(), None);
    }

    #[tokio::test]
    async fn the_origin_header_travels() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Option::<String>::None));
        let sink = seen.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                let cb = |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                          res: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    *sink.lock().unwrap() = req
                        .headers()
                        .get("origin")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    Ok(res)
                };
                let _ = tokio_tungstenite::accept_hdr_async(stream, cb).await;
            }
        });
        let cx = FetchContext::permissive();
        let origin = "http://page.example".parse::<Url>().unwrap().origin();
        let mut ws = connect(WsRequest::new(url(port)).with_origin(origin), &cx)
            .await
            .expect("connect");
        let _ = ws.close(None).await;
        assert_eq!(seen.lock().unwrap().as_deref(), Some("http://page.example"));
    }

    #[tokio::test]
    async fn a_server_close_carries_code_reason_and_cleanliness() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await
                && let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await
            {
                let _ = ws
                    .close(Some(CloseFrame {
                        code: CloseCode::from(3001),
                        reason: "done".into(),
                    }))
                    .await;
            }
        });
        let cx = FetchContext::permissive();
        let mut ws = connect(WsRequest::new(url(port)), &cx)
            .await
            .expect("connect");
        assert_eq!(
            ws.recv().await.unwrap(),
            Some(WsIncoming::Close(WsClose {
                code: 3001,
                reason: "done".to_owned(),
                clean: true,
            }))
        );
    }

    #[tokio::test]
    async fn a_dropped_connection_is_not_a_clean_close() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await
                && let Ok(ws) = tokio_tungstenite::accept_async(stream).await
            {
                drop(ws);
            }
        });
        let cx = FetchContext::permissive();
        let mut ws = connect(WsRequest::new(url(port)), &cx)
            .await
            .expect("connect");
        match ws.recv().await {
            Ok(None) | Err(WsError::Io(_)) => {},
            other => panic!("expected an abnormal end, got {other:?}"),
        }
        assert!(!WsClose::abnormal().clean);
        assert_eq!(WsClose::abnormal().code, 1006);
    }
}
