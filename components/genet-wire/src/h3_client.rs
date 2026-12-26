use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::{Buf, Bytes};
use h3::client::{RequestStream, SendRequest};
use h3::error::{Code, StreamError};
use url::{Host, Url};

use crate::dial;
use crate::network::NameFinder;
use crate::{BodyStream, H3Route, RawResponse, WireRequest};

mod links;

pub use links::H3Links;

const HANDSHAKE_LIMIT: Duration = Duration::from_secs(4);
const MOST_ADDRESSES: usize = 4;
const LOST_AFTER: Duration = Duration::from_secs(15);
const PROBE_EVERY: Duration = Duration::from_secs(5);

type Sender = SendRequest<h3_quinn::OpenStreams, Bytes>;
type Driver = h3::client::Connection<h3_quinn::Connection, Bytes>;
type Stream = RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>;

pub(crate) enum Outcome {
    Answered(RawResponse),
    Unsent,
    Lost,
}

struct Refusal {
    unprocessed: bool,
    orderly: bool,
}

impl Refusal {
    const MALFORMED: Self = Self {
        unprocessed: true,
        orderly: true,
    };
}

impl From<StreamError> for Refusal {
    fn from(error: StreamError) -> Self {
        let turned_away = matches!(
            &error,
            StreamError::RemoteTerminate { code, .. }
                if matches!(*code, Code::H3_REQUEST_REJECTED | Code::H3_VERSION_FALLBACK)
        );
        let closing = matches!(error, StreamError::RemoteClosing { .. });
        Self {
            unprocessed: turned_away || closing || matches!(error, StreamError::HeaderTooBig { .. }),
            orderly: closing || error.is_h3_no_error(),
        }
    }
}

async fn connect(
    config: &quinn::ClientConfig,
    certified: &str,
    route: &H3Route,
    names: Option<&dyn NameFinder>,
) -> Option<(quinn::Endpoint, quinn::Connection, Driver, Sender)> {
    let addresses = dial::addresses(names, &route.host).await.ok()?;
    for address in addresses.into_iter().take(MOST_ADDRESSES) {
        let address = SocketAddr::new(address, route.port);
        let local: SocketAddr = if address.is_ipv4() {
            (Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let Ok(endpoint) = quinn::Endpoint::client(local) else {
            continue;
        };
        let Ok(connecting) = endpoint.connect_with(config.clone(), address, certified) else {
            continue;
        };
        let Ok(Ok(connection)) = tokio::time::timeout(HANDSHAKE_LIMIT, connecting).await else {
            continue;
        };
        let (driver, sender) = h3::client::new(h3_quinn::Connection::new(connection.clone()))
            .await
            .ok()?;
        return Some((endpoint, connection, driver, sender));
    }
    None
}

async fn ask(
    sender: &mut Sender,
    request: &WireRequest,
    route: &H3Route,
) -> Result<RawResponse, Refusal> {
    let head = head_of(request, route).ok_or(Refusal::MALFORMED)?;
    let mut sending = Sending(Some(sender.send_request(head).await?));
    if let Some(stream) = &mut sending.0 {
        match send_body(stream, request.body.clone()).await {
            Ok(()) => {},
            Err(StreamError::RemoteTerminate {
                code: Code::H3_NO_ERROR,
                ..
            }) => stream.stop_stream(Code::H3_NO_ERROR),
            Err(error) => return Err(error.into()),
        }
    }
    let mut stream = sending.0.take().ok_or(Refusal::MALFORMED)?;
    loop {
        let head = stream.recv_response().await?;
        if !head.status().is_informational() {
            return Ok(RawResponse {
                status: head.status().as_u16(),
                headers: crate::text_headers(head.headers()),
                body: body_of(stream),
            });
        }
    }
}

struct Sending(Option<Stream>);

impl Drop for Sending {
    fn drop(&mut self) {
        if let Some(stream) = &mut self.0 {
            stream.stop_stream(Code::H3_REQUEST_CANCELLED);
        }
    }
}

fn body_of(stream: Stream) -> BodyStream {
    Box::pin(futures_util::stream::try_unfold(
        stream,
        |mut stream| async move {
            let chunk = stream.recv_data().await.map_err(io::Error::other)?;
            Ok(chunk.map(|mut chunk| (chunk.copy_to_bytes(chunk.remaining()), stream)))
        },
    ))
}

async fn send_body(stream: &mut Stream, body: Option<Bytes>) -> Result<(), StreamError> {
    if let Some(body) = body.filter(|body| !body.is_empty()) {
        stream.send_data(body).await?;
    }
    stream.finish().await
}

fn head_of(request: &WireRequest, route: &H3Route) -> Option<http::Request<()>> {
    let mut url = request.url.clone();
    url.set_fragment(None);
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    let used = match route.port {
        443 => route.host.clone(),
        port => format!("{}:{port}", route.host),
    };
    let mut head = http::Request::builder()
        .method(request.method.clone())
        .uri(url.as_str())
        .header("alt-used", used);
    for (name, value) in &request.headers {
        head = head.header(name.as_str(), value.as_str());
    }
    let mut head = head.body(()).ok()?;
    let length = request.body.as_ref().map_or(0, Bytes::len);
    if length > 0 && !head.headers().contains_key(http::header::CONTENT_LENGTH) {
        head.headers_mut()
            .insert(http::header::CONTENT_LENGTH, length.into());
    }
    Some(head)
}

fn certified_name(url: &Url) -> Option<String> {
    Some(match url.host()? {
        Host::Domain(name) => name.to_owned(),
        Host::Ipv4(address) => address.to_string(),
        Host::Ipv6(address) => address.to_string(),
    })
}

pub fn webpki_config() -> Option<quinn::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .ok()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    tls.alpn_protocols = vec![b"h3".to_vec()];
    Some(quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(tls).ok()?,
    )))
}

fn with_probes(mut config: quinn::ClientConfig) -> quinn::ClientConfig {
    let mut transport = quinn::TransportConfig::default();
    transport
        .max_idle_timeout(LOST_AFTER.try_into().ok())
        .keep_alive_interval(Some(PROBE_EVERY));
    config.transport_config(Arc::new(transport));
    config
}

#[cfg(test)]
mod tests;
