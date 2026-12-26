use std::io;
use std::sync::Arc;

use hyper_util::rt::TokioIo;
use url::Url;

pub use tokio_tungstenite::tungstenite;
pub use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

use crate::dial::Dial;
use crate::network::Network;
use crate::{ProxyFault, Wire, WireError};

pub type Connection = WebSocketStream<MaybeTlsStream<TokioIo<Wire>>>;
pub type HandshakeResponse = http::Response<Option<Vec<u8>>>;

/// # Errors
///
/// When the server can't be reached, or answers the handshake with something else.
pub async fn connect(
    network: &Network,
    request: http::Request<()>,
) -> Result<(Connection, HandshakeResponse), tungstenite::Error> {
    connect_with(network, request, None).await
}

/// # Errors
///
/// As for [`connect`].
pub async fn connect_with(
    network: &Network,
    request: http::Request<()>,
    tls: Option<Arc<rustls::ClientConfig>>,
) -> Result<(Connection, HandshakeResponse), tungstenite::Error> {
    let tls = match tls {
        Some(tls) => tls,
        None => Arc::new(crate::hyper::webpki_tls().map_err(insecure)?),
    };
    let wire = reach(network, &request, &tls).await.map_err(broken)?;
    let connector = Some(Connector::Rustls(tls));
    tokio_tungstenite::client_async_tls_with_config(request, TokioIo::new(wire), None, connector)
        .await
}

async fn reach(
    network: &Network,
    request: &http::Request<()>,
    tls: &Arc<rustls::ClientConfig>,
) -> Result<Wire, WireError> {
    let malformed = |error: &dyn std::fmt::Display| WireError::Broken(error.to_string());
    let address = request.uri().to_string();
    let url = Url::parse(&address).map_err(|error| malformed(&error))?;
    let over_http = match address.strip_prefix("ws") {
        Some(rest) => format!("http{rest}"),
        None => address,
    };
    let target: http::Uri = over_http.parse().map_err(|error| malformed(&error))?;
    let now = network.now();
    let hops = network.hops(&now, &url).await?;
    let mut silent = WireError::Silent;
    for hop in hops {
        let names = now.choice.names.clone();
        let dial = Dial::new(hop.clone(), names, rustls::ClientConfig::clone(tls));
        let wire = dial.open(target.clone(), true).await;
        let unreached = matches!(&wire, Err(WireError::Proxy(_, ProxyFault::Silent)));
        network.note(&hop, !unreached);
        match wire {
            Err(error) if unreached => silent = error,
            wire => return wire,
        }
    }
    Err(silent)
}

fn broken(error: WireError) -> tungstenite::Error {
    tungstenite::Error::Io(io::Error::other(error))
}

fn insecure(error: rustls::Error) -> tungstenite::Error {
    tungstenite::Error::Tls(tungstenite::error::TlsError::Rustls(Box::new(error)))
}
