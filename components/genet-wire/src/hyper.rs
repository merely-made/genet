use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, TryStreamExt};
use http::HeaderValue;
use http_body_util::{BodyExt, Full};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::rt::TokioExecutor;

use crate::dial::{self, Dial};
#[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
use crate::h3_client::{H3Links, Outcome};
use crate::network::{Current, Hop, Network, ProxyKind, is_this_computer};
use crate::{
    BodyStream, ProxyFault, RawResponse, Transport, TransportFuture, WireError, WireRequest,
    text_headers,
};

type ReqBody = Full<Bytes>;

type HttpClient = Client<LenientConnector<HttpsConnector<Dial>>, ReqBody>;

struct LenientEof<T>(T);

impl<T: hyper::rt::Read + Unpin> hyper::rt::Read for LenientEof<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        match Pin::new(&mut self.0).poll_read(cx, buf) {
            Poll::Ready(Err(e)) if e.kind() == io::ErrorKind::UnexpectedEof => Poll::Ready(Ok(())),
            other => other,
        }
    }
}

impl<T: hyper::rt::Write + Unpin> hyper::rt::Write for LenientEof<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
    fn is_write_vectored(&self) -> bool {
        self.0.is_write_vectored()
    }
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write_vectored(cx, bufs)
    }
}

impl<T: Connection> Connection for LenientEof<T> {
    fn connected(&self) -> Connected {
        self.0.connected()
    }
}

#[derive(Clone)]
struct LenientConnector<C>(C);

impl<C> tower_service::Service<http::Uri> for LenientConnector<C>
where
    C: tower_service::Service<http::Uri>,
    C::Response: hyper::rt::Read + hyper::rt::Write + Connection + Unpin + Send + 'static,
    C::Future: Send + 'static,
{
    type Response = LenientEof<C::Response>;
    type Error = C::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, C::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }
    fn call(&mut self, dst: http::Uri) -> Self::Future {
        let connecting = self.0.call(dst);
        Box::pin(async move { connecting.await.map(LenientEof) })
    }
}

pub struct DefaultTransport;

impl DefaultTransport {
    pub fn shared() -> Arc<dyn Transport> {
        static SHARED: OnceLock<Arc<HttpTransport>> = OnceLock::new();
        SHARED.get_or_init(|| Arc::new(build_default())).clone()
    }
}

fn build_default() -> HttpTransport {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tls = webpki_tls().expect("the built-in cipher suites fit the built-in versions");
    let transport = HttpTransport::new(tls, true).with_network(Network::shared().clone());
    #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
    if let Some(config) = crate::h3_client::webpki_config() {
        return transport.with_h3(config);
    }
    transport
}

pub(crate) fn webpki_tls() -> Result<rustls::ClientConfig, rustls::Error> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    trusting(roots)
}

fn trusting(roots: rustls::RootCertStore) -> Result<rustls::ClientConfig, rustls::Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

pub struct HttpTransport {
    tls: rustls::ClientConfig,
    retry: bool,
    network: Arc<Network>,
    clients: Mutex<Clients>,
    response_timeout: Option<Duration>,
    #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
    h3: Option<H3Links>,
}

#[derive(Default)]
struct Clients {
    serial: u64,
    by_hop: HashMap<Hop, HttpClient>,
}

impl HttpTransport {
    pub fn new(tls: rustls::ClientConfig, retry_canceled_requests: bool) -> Self {
        Self {
            tls,
            retry: retry_canceled_requests,
            network: Arc::default(),
            clients: Mutex::default(),
            response_timeout: None,
            #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
            h3: None,
        }
    }

    pub fn webpki(retry_canceled_requests: bool) -> Result<Self, rustls::Error> {
        Ok(Self::new(webpki_tls()?, retry_canceled_requests))
    }

    pub fn webpki_with_extra_roots(
        ca_pem: &std::path::Path,
        retry_canceled_requests: bool,
    ) -> Result<Self, String> {
        use rustls::pki_types::CertificateDer;
        use rustls::pki_types::pem::PemObject;

        let mut roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let certs = CertificateDer::pem_file_iter(ca_pem)
            .map_err(|e| format!("reading {}: {e}", ca_pem.display()))?;
        let mut added = 0usize;
        for cert in certs {
            let cert = cert.map_err(|e| format!("parsing {}: {e}", ca_pem.display()))?;
            roots
                .add(cert)
                .map_err(|e| format!("trusting {}: {e}", ca_pem.display()))?;
            added += 1;
        }
        if added == 0 {
            return Err(format!("no certificate in {}", ca_pem.display()));
        }
        let tls = trusting(roots).map_err(|e| format!("TLS configuration: {e}"))?;
        Ok(Self::new(tls, retry_canceled_requests))
    }

    pub fn with_network(mut self, network: Arc<Network>) -> Self {
        self.network = network;
        self
    }

    pub fn with_response_timeout(mut self, timeout: Duration) -> Self {
        self.response_timeout = Some(timeout);
        self
    }

    #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
    pub fn with_h3(mut self, config: quinn::ClientConfig) -> Self {
        self.h3 = Some(H3Links::new(config));
        self
    }

    async fn exchange(&self, request: WireRequest) -> Result<RawResponse, WireError> {
        let now = self.network.now();
        self.follow(&now);
        let hops = self.network.hops(&now, &request.url).await?;
        let mut silent = WireError::Silent;
        for hop in hops {
            let answer = self.through(&now, &hop, &request).await;
            let unreached = matches!(&answer, Err(WireError::Proxy(_, ProxyFault::Silent)));
            self.network.note(&hop, !unreached);
            match answer {
                Err(error) if unreached => silent = error,
                answer => return answer.map(|response| self.watched(&request, response)),
            }
        }
        Err(silent)
    }

    async fn through(
        &self,
        now: &Current,
        hop: &Hop,
        request: &WireRequest,
    ) -> Result<RawResponse, WireError> {
        #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
        if *hop == Hop::Direct
            && let Some((links, route)) = self.h3.as_ref().zip(request.h3.as_ref())
        {
            match links
                .exchange(request, route, now.choice.names.as_ref())
                .await
            {
                Outcome::Answered(response) => return Ok(response),
                Outcome::Unsent => {},
                Outcome::Lost => return Err(WireError::Broken("HTTP/3".to_owned())),
            }
        }
        send_over_tcp(request, &self.client(now, hop), hop).await
    }

    fn client(&self, now: &Current, hop: &Hop) -> HttpClient {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        let build = || {
            let dial = Dial::new(hop.clone(), now.choice.names.clone(), self.tls.clone());
            let connector = HttpsConnectorBuilder::new()
                .with_tls_config(self.tls.clone())
                .https_or_http()
                .enable_http1()
                .enable_http2()
                .wrap_connector(dial);
            Client::builder(TokioExecutor::new())
                .retry_canceled_requests(self.retry)
                .build(LenientConnector(connector))
        };
        if clients.serial != now.serial {
            return build();
        }
        clients
            .by_hop
            .entry(hop.clone())
            .or_insert_with(build)
            .clone()
    }

    fn follow(&self, now: &Current) {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        if clients.serial < now.serial {
            *clients = Clients {
                serial: now.serial,
                by_hop: HashMap::new(),
            };
            #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
            if let Some(links) = &self.h3 {
                links.forget();
            }
        }
    }

    fn watched(&self, request: &WireRequest, response: RawResponse) -> RawResponse {
        if is_this_computer(&request.url) {
            return response;
        }
        RawResponse {
            body: Box::pin(WhileOnline {
                body: Some(response.body),
                network: self.network.clone(),
            }),
            ..response
        }
    }
}

impl Transport for HttpTransport {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        Box::pin(async move {
            match self.response_timeout {
                Some(timeout) => tokio::time::timeout(timeout, self.exchange(request))
                    .await
                    .unwrap_or(Err(WireError::Silent)),
                None => self.exchange(request).await,
            }
        })
    }

    fn network(&self) -> &Arc<Network> {
        &self.network
    }

    fn network_changed(&self) {
        #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
        if let Some(links) = &self.h3 {
            links.forget();
        }
    }
}

struct WhileOnline {
    body: Option<BodyStream>,
    network: Arc<Network>,
}

impl Stream for WhileOnline {
    type Item = io::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.network.is_offline() && self.body.take().is_some() {
            return Poll::Ready(Some(Err(io::Error::other(WireError::Offline))));
        }
        match &mut self.body {
            Some(body) => body.as_mut().poll_next(cx),
            None => Poll::Ready(None),
        }
    }
}

async fn send_over_tcp(
    request: &WireRequest,
    client: &HttpClient,
    hop: &Hop,
) -> Result<RawResponse, WireError> {
    let malformed = |error: &dyn std::fmt::Display| WireError::Broken(error.to_string());
    let uri = http::Uri::try_from(request.url.as_str()).map_err(|error| malformed(&error))?;
    let mut builder = http::Request::builder()
        .method(request.method.clone())
        .uri(uri);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if let Some(login) = relay_login(request, hop) {
        builder = builder.header(http::header::PROXY_AUTHORIZATION, login);
    }
    let req = builder
        .body(Full::new(request.body.clone().unwrap_or_default()))
        .map_err(|error| malformed(&error))?;
    let resp = client
        .request(req)
        .await
        .map_err(|error| WireError::of(&error))?;
    if let Hop::Proxy(proxy) = hop
        && resp.status() == http::StatusCode::PROXY_AUTHENTICATION_REQUIRED
    {
        return Err(WireError::Proxy(proxy.to_string(), ProxyFault::WantsLogin));
    }
    let status = resp.status().as_u16();
    let headers = text_headers(resp.headers());
    let data = resp
        .into_body()
        .into_data_stream()
        .map_err(io::Error::other);
    Ok(RawResponse {
        status,
        headers,
        body: Box::pin(data),
    })
}

fn relay_login(request: &WireRequest, hop: &Hop) -> Option<HeaderValue> {
    let Hop::Proxy(proxy) = hop else { return None };
    let relays = matches!(proxy.kind, ProxyKind::Http | ProxyKind::Https);
    match request.url.scheme() == "http" && relays {
        true => dial::basic(proxy.login.as_ref()?),
        false => None,
    }
}
