#![forbid(unsafe_code)]
use std::future::Future;
use std::pin::Pin;

use bytes::Bytes;
use url::Url;

pub use http;
use http::Method;
pub type BodyStream =
    std::pin::Pin<Box<dyn futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

#[cfg(all(feature = "h3", not(target_arch = "wasm32")))]
pub mod h3_client;
#[cfg(feature = "http")]
pub mod hyper;
#[cfg(all(feature = "websocket", not(target_arch = "wasm32")))]
pub mod websocket;

#[derive(Clone, Debug)]
pub struct WireRequest {
    pub url: Url,
    pub method: Method,
    pub headers: Vec<(String, String)>,
    pub body: Option<Bytes>,
    pub prefer_h3: bool,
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

pub type TransportFuture<'a> = Pin<Box<dyn Future<Output = Option<RawResponse>> + Send + 'a>>;

pub trait Transport: Send + Sync {
    fn send(&self, request: WireRequest) -> TransportFuture<'_>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoTransport;

impl Transport for NoTransport {
    fn send(&self, _request: WireRequest) -> TransportFuture<'_> {
        Box::pin(async { None })
    }
}

#[cfg(all(
    test,
    feature = "http",
    feature = "websocket",
    not(target_arch = "wasm32")
))]
mod tests;
