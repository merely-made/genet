mod altsvc;
mod cache;
mod context;
mod cookie_jar;
mod cors;
mod data_url;
mod decode;
mod fetch;
mod hsts;
mod referrer;
mod request;
mod response;
pub mod transport;
#[cfg(all(feature = "websocket", not(target_arch = "wasm32")))]
mod websocket;

pub use altsvc::{AltSvcStore, InMemoryAltSvc};
pub use cache::{HttpCache, InMemoryHttpCache, NoHttpCache, StoredResponse};
pub use context::{
    AllowAllCsp, CookieRecord, CookieStore, CspChecker, FetchContext, SameSiteContext,
};
pub use cookie::SameSite;
pub use cookie_jar::InMemoryCookieJar;
pub use cors::{InMemoryPreflightCache, PreflightCache};
pub use fetch::fetch;
pub use hsts::{HstsStore, InMemoryHsts};
pub use request::{
    CacheMode, Credentials, Destination, Method, RedirectMode, ReferrerPolicy, Request, RequestMode,
};
pub use response::{BodyStream, Response, ResponseBody, ResponseType};
#[cfg(feature = "hyper-transport")]
pub use transport::hyper::{DefaultTransport, WireTransport};
#[cfg(feature = "hyper-transport")]
pub use genet_wire as wire;
pub use transport::{NoTransport, RawResponse, Transport, TransportFuture, WireRequest};
#[cfg(all(feature = "websocket", not(target_arch = "wasm32")))]
pub use websocket::{
    WebSocket, WsClose, WsError, WsIncoming, WsMessage, WsRequest, connect as connect_websocket,
    is_blocked_port, validate_ws_url,
};
