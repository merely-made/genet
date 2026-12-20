use super::*;
use std::net::SocketAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Stun,
    Turn,
}

#[derive(Clone, Debug)]
pub struct ServerRequest {
    pub host: String,
    pub service: Service,
    pub port: Option<u16>,
    pub transport_specified: bool,
}

pub struct EndpointBatch {
    pub addresses: Vec<SocketAddr>,
    pub remaining_targets: usize,
}

pub trait EndpointLookup: Send {
    fn poll_next(&mut self, now: Instant) -> Poll<Result<Option<EndpointBatch>, ResolveError>>;
    fn next_deadline(&self) -> Option<Instant>;
}

struct Addresses {
    query: Option<Box<dyn Lookup>>,
    port: u16,
}
pub(super) fn address_lookup(query: Box<dyn Lookup>, port: u16) -> Box<dyn EndpointLookup> {
    Box::new(Addresses {
        query: Some(query),
        port,
    })
}
impl EndpointLookup for Addresses {
    fn next_deadline(&self) -> Option<Instant> {
        self.query.as_ref().map(|q| q.next_deadline())
    }
    fn poll_next(&mut self, now: Instant) -> Poll<Result<Option<EndpointBatch>, ResolveError>> {
        let Some(query) = &mut self.query else {
            return Poll::Ready(Ok(None));
        };
        match query.poll(now) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(result) => {
                self.query = None;
                Poll::Ready(result.map(|addresses| {
                    Some(EndpointBatch {
                        addresses: addresses
                            .into_iter()
                            .map(|ip| SocketAddr::new(ip, self.port))
                            .collect(),
                        remaining_targets: 0,
                    })
                }))
            }
        }
    }
}
