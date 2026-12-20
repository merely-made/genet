use std::sync::Arc;

pub use tokio_tungstenite::tungstenite;
pub use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};
pub type Connection = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
pub type HandshakeResponse = http::Response<Option<Vec<u8>>>;

fn default_connector() -> Result<Connector, tungstenite::Error> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| tungstenite::Error::Tls(tungstenite::error::TlsError::Rustls(Box::new(e))))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(tls)))
}

pub async fn connect(
    request: http::Request<()>,
) -> Result<(Connection, HandshakeResponse), tungstenite::Error> {
    connect_with(request, None).await
}
pub async fn connect_with(
    request: http::Request<()>,
    connector: Option<Connector>,
) -> Result<(Connection, HandshakeResponse), tungstenite::Error> {
    let connector = match connector {
        Some(c) => c,
        None => default_connector()?,
    };
    tokio_tungstenite::connect_async_tls_with_config(request, None, false, Some(connector)).await
}
