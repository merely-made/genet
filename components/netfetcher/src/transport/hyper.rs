use super::{RawResponse, Transport, TransportFuture, WireRequest};
use crate::request::Method;
use genet_wire::{Network, WireError};
use std::sync::{Arc, OnceLock};

pub struct DefaultTransport {
    engine: WireTransport,
}
impl DefaultTransport {
    pub fn shared() -> Arc<dyn Transport> {
        static SHARED: OnceLock<Arc<DefaultTransport>> = OnceLock::new();
        SHARED
            .get_or_init(|| {
                Arc::new(Self {
                    engine: WireTransport::new(genet_wire::hyper::DefaultTransport::shared()),
                })
            })
            .clone()
    }
}
impl Transport for DefaultTransport {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        self.engine.send(request)
    }
    fn network(&self) -> &Arc<Network> {
        self.engine.network()
    }
    fn network_changed(&self) {
        self.engine.network_changed();
    }
}
pub struct WireTransport {
    engine: Arc<dyn genet_wire::Transport>,
}
impl WireTransport {
    pub fn new(engine: Arc<dyn genet_wire::Transport>) -> Self {
        Self { engine }
    }
}
impl Transport for WireTransport {
    fn send(&self, request: WireRequest) -> TransportFuture<'_> {
        let Some(method) = http_method(&request.method) else {
            let error = WireError::Broken(format!("no method is named {:?}", request.method));
            return Box::pin(async { Err(error) });
        };
        let request = genet_wire::WireRequest {
            url: request.url,
            method,
            headers: request.headers,
            body: request.body,
            h3: request.h3.map(|route| genet_wire::H3Route {
                host: route.host,
                port: route.port,
            }),
        };
        Box::pin(async move {
            self.engine.send(request).await.map(|response| RawResponse {
                status: response.status,
                headers: response.headers,
                body: response.body,
            })
        })
    }
    fn network(&self) -> &Arc<Network> {
        self.engine.network()
    }
    fn network_changed(&self) {
        self.engine.network_changed();
    }
}
fn http_method(method: &Method) -> Option<genet_wire::http::Method> {
    use genet_wire::http;
    match method {
        Method::Get => Some(http::Method::GET),
        Method::Head => Some(http::Method::HEAD),
        Method::Post => Some(http::Method::POST),
        Method::Put => Some(http::Method::PUT),
        Method::Delete => Some(http::Method::DELETE),
        Method::Patch => Some(http::Method::PATCH),
        Method::Options => Some(http::Method::OPTIONS),
        Method::Other(token) => http::Method::from_bytes(token.as_bytes()).ok(),
    }
}

#[cfg(test)]
mod method_tests {
    use super::*;

    #[test]
    fn wire_refuses_invalid_custom_method_without_replacing_it_with_get() {
        assert!(http_method(&Method::Other("BAD METHOD".into())).is_none());
        assert_eq!(
            http_method(&Method::Other("REPORT".into()))
                .unwrap()
                .as_str(),
            "REPORT"
        );
    }
}
