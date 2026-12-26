use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::hyper::HttpTransport;
use crate::{CertificateFault, ProxyFault, RawResponse, Transport, WireRequest};

type Seen = Arc<Mutex<Vec<String>>>;

struct Fixed(Vec<Hop>);

impl ProxyFinder for Fixed {
    fn hops<'a>(&'a self, _url: &'a Url) -> Finding<'a, Result<Vec<Hop>, WireError>> {
        Box::pin(async { Ok(self.0.clone()) })
    }
}

struct Book(Mutex<Vec<String>>);

impl NameFinder for Book {
    fn addresses<'a>(&'a self, host: &'a str) -> Finding<'a, Result<Vec<IpAddr>, WireError>> {
        self.0.lock().unwrap().push(host.to_owned());
        Box::pin(async move {
            match host.ends_with(".example") {
                true => Ok(vec![Ipv4Addr::LOCALHOST.into()]),
                false => Ok(Vec::new()),
            }
        })
    }
}

fn request(url: &str) -> WireRequest {
    WireRequest {
        url: Url::parse(url).unwrap(),
        method: http::Method::GET,
        headers: Vec::new(),
        body: None,
        h3: None,
    }
}

async fn text(response: RawResponse) -> String {
    let mut body = response.body;
    let mut read = Vec::new();
    while let Some(chunk) = body.next().await {
        read.extend_from_slice(&chunk.unwrap());
    }
    String::from_utf8(read).unwrap()
}

fn proxy(kind: ProxyKind, port: u16, login: Option<(&str, &str)>) -> Hop {
    Hop::Proxy(Proxy {
        kind,
        host: "127.0.0.1".into(),
        port,
        login: login.map(|(user, password)| Login {
            user: user.into(),
            password: password.into(),
        }),
    })
}

fn through(hops: Vec<Hop>) -> Arc<Network> {
    Network::chosen(NetworkChoice {
        proxies: Some(Arc::new(Fixed(hops))),
        ..NetworkChoice::default()
    })
}

fn transport(network: &Arc<Network>) -> HttpTransport {
    HttpTransport::webpki(false)
        .unwrap()
        .with_network(network.clone())
        .with_response_timeout(Duration::from_secs(20))
}

async fn unused_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

async fn head(stream: &mut BufReader<TcpStream>) -> String {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if stream.read_line(&mut head).await.unwrap() == 0 {
            break;
        }
    }
    head
}

async fn http_proxy(answer: &'static str, onward: Option<u16>) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let noted = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let noted = noted.clone();
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let head = head(&mut stream).await;
                let tunnels = head.starts_with("CONNECT ");
                noted.lock().unwrap().push(head);
                stream.write_all(answer.as_bytes()).await.unwrap();
                if let (true, Some(onward)) = (tunnels, onward) {
                    let mut server = TcpStream::connect(("127.0.0.1", onward)).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut server).await;
                }
            });
        }
    });
    (port, seen)
}

async fn socks_proxy(login: Option<(&'static str, &'static str)>, onward: u16) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let noted = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let noted = noted.clone();
            tokio::spawn(async move {
                assert_eq!(stream.read_u8().await.unwrap(), 5);
                let mut offered = vec![0; stream.read_u8().await.unwrap().into()];
                stream.read_exact(&mut offered).await.unwrap();
                let wanted = if login.is_some() { 2 } else { 0 };
                if !offered.contains(&wanted) {
                    stream.write_all(&[5, 0xff]).await.unwrap();
                    return;
                }
                stream.write_all(&[5, wanted]).await.unwrap();
                if let Some((user, password)) = login {
                    assert_eq!(stream.read_u8().await.unwrap(), 1);
                    let given = (word(&mut stream).await, word(&mut stream).await);
                    let right = given == (user.to_owned(), password.to_owned());
                    stream.write_all(&[1, u8::from(!right)]).await.unwrap();
                    if !right {
                        return;
                    }
                }
                let mut ask = [0; 4];
                stream.read_exact(&mut ask).await.unwrap();
                assert_eq!(ask, [5, 1, 0, 3], "the proxy looks the name up");
                let host = word(&mut stream).await;
                let port = stream.read_u16().await.unwrap();
                noted.lock().unwrap().push(format!("{host}:{port}"));
                stream
                    .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .unwrap();
                let mut server = TcpStream::connect(("127.0.0.1", onward)).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut stream, &mut server).await;
            });
        }
    });
    (port, seen)
}

async fn word(stream: &mut TcpStream) -> String {
    let mut word = vec![0; stream.read_u8().await.unwrap().into()];
    stream.read_exact(&mut word).await.unwrap();
    String::from_utf8(word).unwrap()
}

const RELAYED: &str = "HTTP/1.1 200 OK\r\ncontent-length: 7\r\n\r\nrelayed";
const TUNNELLED: &str = "HTTP/1.1 200 Connection established\r\n\r\n";

#[tokio::test]
async fn a_plain_page_is_asked_of_the_proxy_with_its_whole_address() {
    let (port, seen) = http_proxy(RELAYED, None).await;
    let network = through(vec![proxy(ProxyKind::Http, port, Some(("mark", "a:b")))]);
    let answer = transport(&network)
        .send(request("http://tree.example/leaf?x=1"))
        .await
        .unwrap();
    assert_eq!(text(answer).await, "relayed");
    let seen = seen.lock().unwrap().join("");
    assert!(
        seen.starts_with("GET http://tree.example/leaf?x=1 HTTP/1.1\r\n"),
        "{seen}"
    );
    assert!(
        seen.contains("proxy-authorization: Basic bWFyazphOmI=\r\n"),
        "{seen}"
    );
}

#[tokio::test]
async fn a_secure_page_goes_through_a_tunnel_that_names_the_server() {
    let (server, certificate) = secure_server().await;
    let (port, seen) = http_proxy(TUNNELLED, Some(server)).await;
    let network = through(vec![proxy(ProxyKind::Http, port, Some(("mark", "secret")))]);
    let transport = HttpTransport::new(trusting(certificate), false).with_network(network);
    let answer = transport
        .send(request("https://tree.example/leaf"))
        .await
        .unwrap();
    assert_eq!(text(answer).await, "GET /leaf HTTP/1.1");
    let seen = seen.lock().unwrap().join("");
    assert!(
        seen.starts_with("CONNECT tree.example:443 HTTP/1.1\r\n"),
        "{seen}"
    );
    assert!(
        seen.contains("Proxy-Authorization: Basic bWFyazpzZWNyZXQ=\r\n"),
        "{seen}"
    );
}

#[tokio::test]
async fn a_socks_proxy_looks_names_up_itself() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/leaf")
        .with_body("behind socks")
        .create_async()
        .await;
    let onward = server.socket_address().port();
    for login in [None, Some(("mark", "secret"))] {
        let (port, seen) = socks_proxy(login, onward).await;
        let network = through(vec![proxy(ProxyKind::Socks5, port, login)]);
        let answer = transport(&network)
            .send(request("http://tree.example/leaf"))
            .await
            .unwrap();
        assert_eq!(text(answer).await, "behind socks");
        assert_eq!(*seen.lock().unwrap(), ["tree.example:80"]);
    }
}

#[tokio::test]
async fn a_proxy_that_wants_a_login_says_so() {
    let refusal = "HTTP/1.1 407 Proxy Authentication Required\r\ncontent-length: 0\r\n\r\n";
    let (port, _) = http_proxy(refusal, None).await;
    let (socks, _) = socks_proxy(Some(("mark", "secret")), port).await;
    for (hop, url) in [
        (proxy(ProxyKind::Http, port, None), "http://tree.example/"),
        (proxy(ProxyKind::Http, port, None), "https://tree.example/"),
        (
            proxy(ProxyKind::Socks5, socks, None),
            "http://tree.example/",
        ),
        (
            proxy(ProxyKind::Socks5, socks, Some(("mark", "wrong"))),
            "http://tree.example/",
        ),
    ] {
        let Hop::Proxy(named) = &hop else { continue };
        let expected = WireError::Proxy(named.to_string(), ProxyFault::WantsLogin);
        let network = through(vec![hop]);
        let answer = transport(&network).send(request(url)).await;
        assert_eq!(answer.err(), Some(expected), "{url}");
    }
}

#[tokio::test]
async fn a_tunnel_the_proxy_refuses_is_not_tried_elsewhere() {
    let refusal = "HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\n\r\n";
    let (first, _) = http_proxy(refusal, None).await;
    let (second, seen) = http_proxy(TUNNELLED, None).await;
    let hops = [first, second].map(|port| proxy(ProxyKind::Http, port, None));
    let network = through(hops.to_vec());
    let answer = transport(&network)
        .send(request("https://tree.example/"))
        .await;
    let expected = WireError::Proxy(format!("127.0.0.1:{first}"), ProxyFault::Refused);
    assert_eq!(answer.err(), Some(expected));
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_next_proxy_takes_over_from_one_that_does_not_answer() {
    let gone = proxy(ProxyKind::Http, unused_port().await, None);
    let (port, seen) = http_proxy(RELAYED, None).await;
    let network = through(vec![gone.clone(), proxy(ProxyKind::Http, port, None)]);
    let transport = transport(&network);
    let answer = transport
        .send(request("http://tree.example/"))
        .await
        .unwrap();
    assert_eq!(text(answer).await, "relayed");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let order = network.silent_last(vec![gone.clone(), Hop::Direct]);
    assert_eq!(order, [Hop::Direct, gone]);
}

#[tokio::test]
async fn a_silent_proxy_is_never_gone_around() {
    let port = unused_port().await;
    let names = Arc::new(Book(Mutex::default()));
    let network = Network::chosen(NetworkChoice {
        proxies: Some(Arc::new(Fixed(vec![proxy(ProxyKind::Http, port, None)]))),
        names: Some(names.clone()),
        offline: false,
    });
    for url in ["http://tree.example/", "https://tree.example/"] {
        let answer = transport(&network).send(request(url)).await;
        let expected = WireError::Proxy(format!("127.0.0.1:{port}"), ProxyFault::Silent);
        assert_eq!(answer.err(), Some(expected), "{url}");
    }
    assert!(
        names.0.lock().unwrap().is_empty(),
        "no name was looked up here"
    );
}

#[tokio::test]
async fn this_computer_is_reached_directly_and_while_offline() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/")
        .with_body("here")
        .create_async()
        .await;
    let port = server.socket_address().port();
    let network = Network::chosen(NetworkChoice {
        proxies: Some(Arc::new(Fixed(vec![proxy(
            ProxyKind::Http,
            unused_port().await,
            None,
        )]))),
        names: None,
        offline: true,
    });
    for host in ["127.0.0.1", "localhost", "tree.localhost."] {
        let url = Url::parse(&format!("http://{host}:{port}/")).unwrap();
        assert!(is_this_computer(&url) && network.reaches(&url), "{host}");
    }
    let transport = transport(&network);
    let near = transport.send(request(&format!("http://127.0.0.1:{port}/")));
    assert_eq!(text(near.await.unwrap()).await, "here");
    let far = transport.send(request("http://tree.example/")).await;
    assert_eq!(far.err(), Some(WireError::Offline));
    for url in [
        "gemini://127.0.0.1/",
        "gopher://localhost/",
        "http://[::1]/",
    ] {
        assert!(is_this_computer(&Url::parse(url).unwrap()), "{url}");
    }
    for url in [
        "http://tree.example/",
        "http://192.168.1.4/",
        "http://169.254.1.4/",
        "http://[2001:db8::1]/",
        "gemini://192.168.1.4/",
    ] {
        assert!(!is_this_computer(&Url::parse(url).unwrap()), "{url}");
    }
}

#[tokio::test]
async fn addresses_of_the_same_cable_need_no_proxy_but_are_not_reached_offline() {
    let chosen = |offline| NetworkChoice {
        proxies: Some(Arc::new(Fixed(vec![proxy(ProxyKind::Http, 1, None)]))),
        names: None,
        offline,
    };
    for url in ["http://169.254.1.4/", "http://[fe80::1]/"] {
        let url = Url::parse(url).unwrap();
        let network = Network::chosen(chosen(false));
        assert_eq!(
            network.hops(&network.now(), &url).await,
            Ok(vec![Hop::Direct])
        );
        let network = Network::chosen(chosen(true));
        assert_eq!(
            network.hops(&network.now(), &url).await,
            Err(WireError::Offline)
        );
    }
}

#[tokio::test]
async fn going_offline_ends_a_page_that_is_still_arriving() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let start = "HTTP/1.1 200 OK\r\ncontent-length: 100000\r\n\r\n";
        stream.write_all(start.as_bytes()).await.unwrap();
        while stream.write_all(b"some words ").await.is_ok() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    let choice = NetworkChoice {
        names: Some(Arc::new(Book(Mutex::default()))),
        ..NetworkChoice::default()
    };
    let network = Network::chosen(choice.clone());
    let transport = transport(&network);
    let page = request(&format!("http://tree.example:{port}/"));
    let mut body = transport.send(page).await.unwrap().body;
    assert!(body.next().await.unwrap().is_ok());
    network.choose(NetworkChoice {
        offline: true,
        ..choice
    });
    let end = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match body.next().await {
                Some(Ok(_)) => {},
                end => return end,
            }
        }
    });
    assert!(end.await.unwrap().unwrap().is_err());
    assert!(body.next().await.is_none());
}

#[tokio::test]
async fn names_come_from_the_chosen_service_except_for_this_computer() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/")
        .with_body("found")
        .create_async()
        .await;
    let port = server.socket_address().port();
    let names = Arc::new(Book(Mutex::default()));
    let network = Network::chosen(NetworkChoice {
        names: Some(names.clone()),
        ..NetworkChoice::default()
    });
    let transport = transport(&network);
    for host in ["tree.example", "localhost"] {
        let answer = transport.send(request(&format!("http://{host}:{port}/")));
        assert_eq!(text(answer.await.unwrap()).await, "found");
    }
    let lost = transport.send(request("http://tree.nowhere/")).await;
    assert_eq!(
        lost.err(),
        Some(WireError::NoAddress("tree.nowhere".into()))
    );
    assert_eq!(*names.0.lock().unwrap(), ["tree.example", "tree.nowhere"]);
}

#[tokio::test]
async fn a_new_choice_leaves_old_connections_behind() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let opened = Arc::new(AtomicUsize::new(0));
    let count = opened.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                while !head(&mut stream).await.is_empty() {
                    stream.write_all(RELAYED.as_bytes()).await.unwrap();
                }
            });
        }
    });
    let choice = NetworkChoice {
        names: Some(Arc::new(Book(Mutex::default()))),
        ..NetworkChoice::default()
    };
    let network = Network::chosen(choice.clone());
    let transport = transport(&network);
    let url = format!("http://tree.example:{port}/");
    for expected in [1, 1, 2] {
        if expected == 2 {
            network.choose(choice.clone());
        }
        text(transport.send(request(&url)).await.unwrap()).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(opened.load(Ordering::SeqCst), expected);
    }
}

#[tokio::test]
async fn a_server_that_is_not_there_refuses() {
    let network = Network::chosen(NetworkChoice {
        names: Some(Arc::new(Book(Mutex::default()))),
        ..NetworkChoice::default()
    });
    let address = format!("http://tree.example:{}/", unused_port().await);
    let answer = transport(&network).send(request(&address)).await;
    assert_eq!(answer.err(), Some(WireError::Refused));
}

#[tokio::test]
async fn a_certificate_for_another_name_is_named_as_the_reason() {
    let (server, certificate) = secure_server().await;
    let network = Network::chosen(NetworkChoice {
        names: Some(Arc::new(Book(Mutex::default()))),
        ..NetworkChoice::default()
    });
    let transport = HttpTransport::new(trusting(certificate), false).with_network(network);
    let answer = transport.send(request(&format!("https://bush.example:{server}/")));
    let expected = WireError::Untrusted(CertificateFault::OtherName);
    assert_eq!(answer.await.err(), Some(expected));
}

#[tokio::test]
async fn a_web_socket_goes_through_the_proxy_too() {
    use crate::websocket::tungstenite::{Message, client::IntoClientRequest};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let onward = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let word = socket.next().await.unwrap().unwrap();
                socket.send(word).await.unwrap();
            });
        }
    });
    let (tunnel, tunnelled) = http_proxy(TUNNELLED, Some(onward)).await;
    let (socks, forwarded) = socks_proxy(None, onward).await;
    for hop in [
        proxy(ProxyKind::Http, tunnel, None),
        proxy(ProxyKind::Socks5, socks, None),
    ] {
        let network = through(vec![hop]);
        let hello = "ws://tree.example/talk".into_client_request().unwrap();
        let (mut socket, _) = crate::websocket::connect(&network, hello).await.unwrap();
        socket.send(Message::Text("leaf".into())).await.unwrap();
        assert_eq!(
            socket.next().await.unwrap().unwrap(),
            Message::Text("leaf".into())
        );
    }
    assert!(tunnelled.lock().unwrap()[0].starts_with("CONNECT tree.example:80 HTTP/1.1\r\n"));
    assert_eq!(*forwarded.lock().unwrap(), ["tree.example:80"]);
}

#[tokio::test]
async fn a_web_socket_does_not_open_while_offline() {
    use crate::websocket::tungstenite::{Error, client::IntoClientRequest};
    let network = Network::chosen(NetworkChoice {
        offline: true,
        ..NetworkChoice::default()
    });
    let hello = "wss://tree.example/talk".into_client_request().unwrap();
    let Err(Error::Io(error)) = crate::websocket::connect(&network, hello).await else {
        panic!("a socket opened while offline");
    };
    assert_eq!(error.to_string(), WireError::Offline.to_string());
}

fn trusting(certificate: rustls::pki_types::CertificateDer<'static>) -> rustls::ClientConfig {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(certificate).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth()
}

async fn secure_server() -> (u16, rustls::pki_types::CertificateDer<'static>) {
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    let certified = rcgen::generate_simple_self_signed(vec!["tree.example".into()]).unwrap();
    let certificate = certified.cert.der().clone();
    let key = PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], PrivateKeyDer::Pkcs8(key))
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    return;
                };
                let mut asked = [0; 1024];
                let length = stream.read(&mut asked).await.unwrap();
                let asked = String::from_utf8_lossy(&asked[..length]).into_owned();
                let line = asked.lines().next().unwrap_or_default();
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{line}",
                    line.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            });
        }
    });
    (port, certificate)
}
