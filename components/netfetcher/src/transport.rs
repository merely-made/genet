use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use genet_wire::{Network, WireError};
use url::Url;

use crate::request::Method;
pub use crate::response::BodyStream;

#[cfg(feature = "hyper-transport")]
pub mod hyper;

#[derive(Clone, Debug)]
pub struct WireRequest {
    pub url: Url,
    pub method: Method,
    pub headers: Vec<(String, String)>,
    pub body: Option<Bytes>,
    pub h3: Option<H3Route>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct H3Route {
    pub host: String,
    pub port: u16,
}

pub struct RawResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: BodyStream,
}

impl RawResponse {
    pub fn once(status: u16, headers: Vec<(String, String)>, body: Bytes) -> Self {
        Self {
            status,
            headers,
            body: Box::pin(futures_util::stream::once(async move {
                Ok::<_, std::io::Error>(body)
            })),
        }
    }
}

pub type TransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<RawResponse, WireError>> + Send + 'a>>;

pub trait Transport: Send + Sync {
    fn send(&self, request: WireRequest) -> TransportFuture<'_>;
    fn network(&self) -> &Arc<Network> {
        Network::shared()
    }
    fn network_changed(&self) {}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoTransport;

impl Transport for NoTransport {
    fn send(&self, _request: WireRequest) -> TransportFuture<'_> {
        Box::pin(async { Err(WireError::Offline) })
    }
}

pub(crate) fn default_transport() -> Arc<dyn Transport> {
    #[cfg(feature = "hyper-transport")]
    {
        hyper::DefaultTransport::shared()
    }
    #[cfg(not(feature = "hyper-transport"))]
    {
        Arc::new(NoTransport)
    }
}
