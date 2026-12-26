use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::StreamExt;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};

use super::*;
use crate::Transport;
use crate::hyper::HttpTransport;

#[derive(Debug)]
struct AnyCertificate;

impl rustls::client::danger::ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer,
        _: &[CertificateDer],
        _: &ServerName,
        _: &[u8],
        _: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn trusting() -> quinn::ClientConfig {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut tls = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCertificate))
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"h3".to_vec()];
    quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls).unwrap()))
}

type ServerStream = h3::server::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>;

#[derive(Clone, Default)]
struct Served {
    port: u16,
    connections: Arc<AtomicUsize>,
    requests: Arc<AtomicUsize>,
}

impl Served {
    fn route(&self) -> H3Route {
        H3Route {
            host: "127.0.0.1".into(),
            port: self.port,
        }
    }

    fn counts(&self) -> (usize, usize) {
        (
            self.connections.load(Ordering::SeqCst),
            self.requests.load(Ordering::SeqCst),
        )
    }
}

async fn serve() -> Served {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
    let mut tls = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(certified.cert.der().to_vec())],
            PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der()).into(),
        )
        .unwrap();
    tls.alpn_protocols = vec![b"h3".to_vec()];
    let config =
        quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls).unwrap()));
    let endpoint = quinn::Endpoint::server(config, "127.0.0.1:0".parse().unwrap()).unwrap();
    let served = Served {
        port: endpoint.local_addr().unwrap().port(),
        ..Served::default()
    };
    let counts = served.clone();
    tokio::spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let counts = counts.clone();
            tokio::spawn(async move {
                let Ok(connection) = incoming.await else {
                    return;
                };
                counts.connections.fetch_add(1, Ordering::SeqCst);
                let over = h3_quinn::Connection::new(connection.clone());
                let Ok(mut requests) = h3::server::Connection::new(over).await else {
                    return;
                };
                while let Ok(Some(resolver)) = requests.accept().await {
                    let Ok((head, stream)) = resolver.resolve_request().await else {
                        break;
                    };
                    counts.requests.fetch_add(1, Ordering::SeqCst);
                    tokio::spawn(answer(head, stream, connection.clone()));
                }
            });
        }
    });
    served
}

async fn answer(head: http::Request<()>, mut stream: ServerStream, connection: quinn::Connection) {
    let mut body = Vec::new();
    while let Ok(Some(mut chunk)) = stream.recv_data().await {
        body.extend_from_slice(&chunk.copy_to_bytes(chunk.remaining()));
    }
    let ok = || http::Response::builder().status(200);
    match head.uri().path() {
        "/break" => connection.close(0x102_u32.into(), b"gone"),
        "/turned-away" => stream.stop_stream(Code::H3_REQUEST_REJECTED),
        "/early" => {
            let hints = http::Response::builder().status(103).body(()).unwrap();
            let _ = stream.send_response(hints).await;
            let _ = stream.send_response(ok().body(()).unwrap()).await;
            let _ = stream.send_data(Bytes::from_static(b"the answer")).await;
            let _ = stream.finish().await;
        },
        "/slow" => {
            let _ = stream.send_response(ok().body(()).unwrap()).await;
            let _ = stream.send_data(Bytes::from_static(b"first ")).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = stream.send_data(Bytes::from_static(b"second")).await;
            let _ = stream.finish().await;
        },
        "/large" => {
            let _ = stream.send_response(ok().body(()).unwrap()).await;
            for part in 0..48_u8 {
                let _ = stream.send_data(Bytes::from(vec![part; 64 * 1024])).await;
            }
            let _ = stream.finish().await;
        },
        _ => {
            let seen = |name: &str| {
                head.headers()
                    .get(name)
                    .cloned()
                    .unwrap_or(http::HeaderValue::from_static("-"))
            };
            let authority = head.uri().authority().map_or("-", |name| name.as_str());
            let answer = ok()
                .header("x-alt-used", seen("alt-used"))
                .header("x-length", seen("content-length"))
                .header("x-authority", authority)
                .body(())
                .unwrap();
            let _ = stream.send_response(answer).await;
            let _ = stream.send_data(Bytes::from(body)).await;
            let _ = stream.finish().await;
        },
    }
}

fn request(method: http::Method, url: &str) -> WireRequest {
    WireRequest {
        url: Url::parse(url).unwrap(),
        method,
        headers: Vec::new(),
        body: None,
        h3: None,
    }
}

fn get(path: &str) -> WireRequest {
    request(http::Method::GET, &format!("https://127.0.0.1{path}"))
}

fn post(path: &str, body: &'static [u8]) -> WireRequest {
    WireRequest {
        body: Some(Bytes::from_static(body)),
        ..request(http::Method::POST, &format!("https://127.0.0.1{path}"))
    }
}

async fn text(response: RawResponse) -> Vec<u8> {
    let mut body = response.body;
    let mut read = Vec::new();
    while let Some(chunk) = body.next().await {
        read.extend_from_slice(&chunk.unwrap());
    }
    read
}

fn header<'a>(response: &'a RawResponse, name: &str) -> &'a str {
    response
        .headers
        .iter()
        .find_map(|(held, value)| (held == name).then_some(value.as_str()))
        .unwrap()
}

async fn open(links: &H3Links, route: &H3Route) {
    for _ in 0..300 {
        if let Outcome::Answered(response) = links.exchange(&get("/open"), route, None).await {
            text(response).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no connection was opened");
}

async fn answered(links: &H3Links, request: WireRequest, route: &H3Route) -> RawResponse {
    match links.exchange(&request, route, None).await {
        Outcome::Answered(response) => response,
        Outcome::Unsent => panic!("the request was not sent"),
        Outcome::Lost => panic!("the request was lost"),
    }
}

#[tokio::test]
async fn requests_share_one_connection_that_opens_in_the_background() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    let first = links.exchange(&get("/open"), &route, None).await;
    assert!(matches!(first, Outcome::Unsent));
    open(&links, &route).await;
    for _ in 0..3 {
        let response = answered(&links, get("/again"), &route).await;
        assert_eq!(response.status, 200);
        text(response).await;
    }
    assert_eq!(served.counts(), (1, 4));
}

#[tokio::test]
async fn a_request_names_the_route_the_site_and_its_length() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    open(&links, &route).await;
    let response = answered(&links, post("/form", b"posted"), &route).await;
    assert_eq!(
        header(&response, "x-alt-used"),
        format!("127.0.0.1:{}", served.port)
    );
    assert_eq!(header(&response, "x-authority"), "127.0.0.1");
    assert_eq!(header(&response, "x-length"), "6");
    assert_eq!(text(response).await, b"posted");
}

#[tokio::test]
async fn early_hints_come_before_the_answer() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    open(&links, &route).await;
    let response = answered(&links, get("/early"), &route).await;
    assert_eq!(response.status, 200);
    assert_eq!(text(response).await, b"the answer");
}

#[tokio::test]
async fn a_body_is_read_to_its_end_after_the_links_are_forgotten() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    open(&links, &route).await;
    let slow = answered(&links, get("/slow"), &route).await;
    links.forget();
    assert_eq!(text(slow).await, b"first second");
    open(&links, &route).await;
    assert_eq!(served.connections.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_large_body_arrives_in_parts() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    open(&links, &route).await;
    let mut response = answered(&links, get("/large"), &route).await;
    let first = response.body.next().await.unwrap().unwrap();
    assert!(first.len() < 48 * 64 * 1024);
    let rest = text(response).await;
    assert_eq!(first.len() + rest.len(), 48 * 64 * 1024);
    assert_eq!(rest.last(), Some(&47));
}

#[tokio::test]
async fn a_broken_connection_never_repeats_a_form() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    open(&links, &route).await;
    let form = links
        .exchange(&post("/break", b"order"), &route, None)
        .await;
    assert!(matches!(form, Outcome::Lost));
    let rested = links.exchange(&get("/open"), &route, None).await;
    assert!(matches!(rested, Outcome::Unsent));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(served.connections.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_request_the_server_turned_away_may_be_sent_again() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = served.route();
    open(&links, &route).await;
    let form = links
        .exchange(&post("/turned-away", b"order"), &route, None)
        .await;
    assert!(
        matches!(form, Outcome::Unsent),
        "a form the server never processed can go another way"
    );
}

struct Here;

impl NameFinder for Here {
    fn addresses<'a>(
        &'a self,
        host: &'a str,
    ) -> crate::network::Finding<'a, Result<Vec<std::net::IpAddr>, crate::WireError>> {
        assert_eq!(host, "tree.example");
        Box::pin(async { Ok(vec![Ipv4Addr::LOCALHOST.into()]) })
    }
}

#[tokio::test]
async fn a_route_is_found_through_the_chosen_name_service() {
    let served = serve().await;
    let links = H3Links::new(trusting());
    let route = H3Route {
        host: "tree.example".into(),
        port: served.port,
    };
    let names: Arc<dyn NameFinder> = Arc::new(Here);
    let mut answer = Outcome::Unsent;
    for _ in 0..300 {
        answer = links.exchange(&get("/open"), &route, Some(&names)).await;
        if matches!(answer, Outcome::Answered(_)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(matches!(answer, Outcome::Answered(_)));
}

#[tokio::test]
async fn a_transport_starts_over_tcp_and_moves_to_the_offered_route() {
    let served = serve().await;
    let mut server = mockito::Server::new_async().await;
    let over_tcp = server
        .mock("GET", "/page")
        .with_body("over tcp")
        .expect(1)
        .create_async()
        .await;
    let transport = HttpTransport::webpki(false).unwrap().with_h3(trusting());
    let page = WireRequest {
        h3: Some(served.route()),
        ..request(http::Method::GET, &format!("{}/page", server.url()))
    };
    let first = transport.send(page.clone()).await.unwrap();
    assert_eq!(text(first).await, b"over tcp");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let second = transport.send(page).await.unwrap();
    assert_eq!(
        header(&second, "x-alt-used"),
        format!("127.0.0.1:{}", served.port)
    );
    over_tcp.assert_async().await;
}

#[tokio::test]
async fn a_transport_repeats_a_get_over_tcp_and_gives_a_form_up() {
    let served = serve().await;
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/open")
        .with_body("over tcp")
        .create_async()
        .await;
    let get_again = server
        .mock("GET", "/break")
        .with_body("over tcp")
        .expect(1)
        .create_async()
        .await;
    let post_again = server.mock("POST", "/break").expect(0).create_async().await;
    let with_route = |method: http::Method, path: &str| WireRequest {
        h3: Some(served.route()),
        ..request(method, &format!("{}{path}", server.url()))
    };
    for method in [http::Method::GET, http::Method::POST] {
        let transport = HttpTransport::webpki(false).unwrap().with_h3(trusting());
        let opening = transport.send(with_route(http::Method::GET, "/open"));
        text(opening.await.unwrap()).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let safe = method.is_safe();
        let answer = transport.send(with_route(method, "/break")).await;
        assert_eq!(answer.is_ok(), safe);
    }
    assert_eq!(served.requests.load(Ordering::SeqCst), 2);
    get_again.assert_async().await;
    post_again.assert_async().await;
}
