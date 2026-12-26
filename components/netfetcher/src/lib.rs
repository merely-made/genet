mod altsvc;
mod cache;
mod context;
mod cookie_jar;
mod cors;
mod data_url;
mod decode;
mod fetch;
mod filter;
mod hsts;
mod referrer;
mod request;
mod response;
mod same_site;
pub mod transport;
#[cfg(all(feature = "websocket", not(target_arch = "wasm32")))]
mod websocket;

pub use altsvc::{AltSvcStore, H3Offer, InMemoryAltSvc, Offerer, SavedAltSvc};
#[cfg(not(target_arch = "wasm32"))]
pub use cache::DiskHttpCache;
pub use cache::{
    CacheFuture, CacheKey, CachePart, Fingerprint, HttpCache, InMemoryHttpCache, NoHttpCache,
    StoredResponse, registrable_domain, site_of,
};
pub use context::{
    AllowAllCsp, CookieId, CookieRecord, CookieStore, CspChecker, FetchContext, SameSiteContext,
};
pub use cookie::SameSite;
pub use cookie_jar::InMemoryCookieJar;
pub use cors::{InMemoryPreflightCache, PreflightCache};
pub use fetch::fetch;
pub use filter::{Asked, NoFilter, RequestFilter, Verdict};
pub use genet_wire as wire;
pub use genet_wire::{CertificateFault, Network, ProxyFault, WireError};
pub use hsts::{HstsStore, InMemoryHsts};
pub use request::{
    CacheMode, Credentials, Destination, Method, RedirectMode, ReferrerPolicy, Request, RequestMode,
};
pub use response::{BodyStream, CacheState, Internal, Response, ResponseBody, ResponseType};
#[cfg(feature = "hyper-transport")]
pub use transport::hyper::{DefaultTransport, WireTransport};
pub use transport::{H3Route, NoTransport, RawResponse, Transport, TransportFuture, WireRequest};
#[cfg(all(feature = "websocket", not(target_arch = "wasm32")))]
pub use websocket::{
    WebSocket, WsClose, WsError, WsIncoming, WsMessage, WsRequest, connect as connect_websocket,
    is_blocked_port, validate_ws_url,
};
