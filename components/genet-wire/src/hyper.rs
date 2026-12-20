use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures_util::TryStreamExt;
use http_body_util::{BodyExt, Full};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::{Connected, Connection, HttpConnector};
use hyper_util::rt::TokioExecutor;

use super::{RawResponse, Transport, TransportFuture, WireRequest};

type ReqBody = Full<Bytes>;

type HttpClient = Client<LenientConnector<HttpsConnector<HttpConnector>>, ReqBody>;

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

static CLIENT: OnceLock<HttpClient> = OnceLock::new();
static SHARED: OnceLock<Arc<DefaultTransport>> = OnceLock::new();

pub struct DefaultTransport {
    _private: (),
}

impl DefaultTransport {
    pub fn shared() -> Arc<dyn Transport> {
        let shared: Arc<DefaultTransport> = SHARED
            .get_or_init(|| Arc::new(DefaultTransport { _private: () }))
            .clone();
        shared
    }
}

impl Transport for DefaultTransport {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        Box::pin(send(request))
    }
}

pub struct HttpTransport {
    client: HttpClient,
    response_timeout: Option<std::time::Duration>,
    #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
    h3: Option<quinn::ClientConfig>,
}
impl HttpTransport {
    pub fn new(tls: rustls::ClientConfig, retry_canceled_requests: bool) -> Self {
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .build();
        Self::from_connector(connector, retry_canceled_requests)
    }
    pub fn webpki(retry_canceled_requests: bool) -> Result<Self, rustls::Error> {
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_provider_and_webpki_roots(rustls::crypto::ring::default_provider())?
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .build();
        Ok(Self::from_connector(connector, retry_canceled_requests))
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
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS configuration: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
        Ok(Self::new(tls, retry_canceled_requests))
    }
    fn from_connector(connector: HttpsConnector<HttpConnector>, retry: bool) -> Self {
        Self {
            client: Client::builder(TokioExecutor::new())
                .retry_canceled_requests(retry)
                .build(LenientConnector(connector)),
            response_timeout: None,
            #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
            h3: None,
        }
    }
    pub fn with_response_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.response_timeout = Some(timeout);
        self
    }
    #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
    pub fn with_h3(mut self, config: quinn::ClientConfig) -> Self {
        self.h3 = Some(config);
        self
    }
    async fn exchange(&self, request: WireRequest) -> Option<RawResponse> {
        #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
        if request.prefer_h3
            && let Some(config) = &self.h3
            && let Some(response) = crate::h3_client::fetch_h3(
                config.clone(),
                &request.url,
                request.method.clone(),
                &request.headers,
                request.body.clone(),
            )
            .await
        {
            return Some(RawResponse::once(
                response.status,
                response.headers,
                response.body,
            ));
        }
        send_h1(request, &self.client).await
    }
}
impl Transport for HttpTransport {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        Box::pin(async move {
            match self.response_timeout {
                Some(timeout) => tokio::time::timeout(timeout, self.exchange(request))
                    .await
                    .ok()
                    .flatten(),
                None => self.exchange(request).await,
            }
        })
    }
}

async fn send(request: WireRequest) -> Option<RawResponse> {
    #[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
    if request.prefer_h3
        && let Some(h3) = crate::h3_client::fetch_h3_default(
            &request.url,
            request.method.clone(),
            &request.headers,
            request.body.clone(),
        )
        .await
    {
        return Some(RawResponse::once(h3.status, h3.headers, h3.body));
    }

    send_h1(request, shared_client()).await
}

async fn send_h1(request: WireRequest, client: &HttpClient) -> Option<RawResponse> {
    let uri = http::Uri::try_from(request.url.as_str()).ok()?;
    let mut builder = http::Request::builder()
        .method(request.method.clone())
        .uri(uri);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let req = builder
        .body(Full::new(request.body.unwrap_or_default()))
        .ok()?;
    let resp = client.request(req).await.ok()?;
    let status = resp.status().as_u16();
    let headers = collect_headers(resp.headers());
    let data = resp
        .into_body()
        .into_data_stream()
        .map_err(io::Error::other);
    Some(RawResponse {
        status,
        headers,
        body: Box::pin(data),
    })
}

fn shared_client() -> &'static HttpClient {
    CLIENT.get_or_init(build_client)
}

fn build_client() -> HttpClient {
    let _ = rustls::crypto::ring::default_provider().install_default();

    let connector = hyper_rustls::HttpsConnectorBuilder::new().with_webpki_roots();

    let https = connector
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .build();

    Client::builder(TokioExecutor::new()).build(LenientConnector(https))
}

fn collect_headers(map: &http::HeaderMap) -> Vec<(String, String)> {
    map.iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|s| (k.as_str().to_owned(), s.to_owned()))
        })
        .collect()
}
