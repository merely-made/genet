use std::net::IpAddr;
use std::task::Poll;
use std::time::Instant;

mod endpoints;
pub use endpoints::{EndpointBatch, EndpointLookup, ServerRequest, Service};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    V4,
    V6,
}
impl Family {
    pub fn accepts(self, ip: IpAddr) -> bool {
        ip.is_ipv4() == (self == Self::V4)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveError {
    NotFound,
    Timeout,
    Limit,
    Unavailable,
    Invalid,
    Io,
}

pub trait Lookup: Send {
    fn poll(&mut self, now: Instant) -> Poll<Result<Vec<IpAddr>, ResolveError>>;
    fn next_deadline(&self) -> Instant;
}

pub trait Resolver: Send + Sync {
    fn start(
        &self,
        host: &str,
        family: Family,
        now: Instant,
        deadline: Instant,
    ) -> Result<Box<dyn Lookup>, ResolveError>;

    fn start_mdns(
        &self,
        _host: &str,
        _interface: IpAddr,
        _now: Instant,
        _deadline: Instant,
    ) -> Result<Box<dyn Lookup>, ResolveError> {
        Err(ResolveError::Unavailable)
    }

    fn start_server(
        &self,
        request: &ServerRequest,
        family: Family,
        now: Instant,
        deadline: Instant,
    ) -> Result<Box<dyn EndpointLookup>, ResolveError> {
        let port = request
            .port
            .filter(|p| *p != 0)
            .ok_or(ResolveError::Unavailable)?;
        Ok(endpoints::address_lookup(
            self.start(&request.host, family, now, deadline)?,
            port,
        ))
    }
}

#[cfg(feature = "dns")]
mod native;
#[cfg(feature = "dns")]
pub use native::mdns::{MdnsConfig, MdnsDiagnostics};
#[cfg(feature = "dns")]
pub use native::{DnsConfig, DnsLimits, DnsResolver};

pub fn is_mdns_candidate_name(host: &str) -> bool {
    let bytes = host.as_bytes();
    bytes.len() == 42
        && bytes[36..].eq_ignore_ascii_case(b".local")
        && bytes[..36].iter().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
        && bytes[14] == b'4'
        && matches!(bytes[19].to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b')
}
