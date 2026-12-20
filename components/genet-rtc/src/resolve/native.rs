use super::*;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

mod address;
#[cfg(test)]
mod fixture;
mod io;
pub(super) mod mdns;
mod query;
mod service;
#[cfg(test)]
mod tests;
mod wire;

#[derive(Clone, Copy, Debug)]
pub struct DnsLimits {
    pub max_queries: usize,
    pub max_addresses: usize,
    pub max_records: usize,
    pub max_response_bytes: usize,
    pub max_aliases: usize,
    pub max_targets: usize,
    pub max_service_queries: usize,
    pub max_delegations: usize,
    pub timeout: Duration,
    pub retry_interval: Duration,
    pub poll_interval: Duration,
    pub packets_per_poll: usize,
}
impl Default for DnsLimits {
    fn default() -> Self {
        Self {
            max_queries: 32,
            max_addresses: 8,
            max_records: 64,
            max_response_bytes: 16384,
            max_aliases: 8,
            max_targets: 32,
            max_service_queries: 32,
            max_delegations: 8,
            timeout: Duration::from_secs(2),
            retry_interval: Duration::from_millis(250),
            poll_interval: Duration::from_millis(5),
            packets_per_poll: 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DnsConfig {
    pub servers: Vec<SocketAddr>,
    pub limits: DnsLimits,
}
impl DnsConfig {
    pub fn system(limits: DnsLimits) -> Self {
        #[cfg(windows)]
        let addresses: Vec<IpAddr> = ipconfig::get_adapters()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| a.oper_status() == ipconfig::OperStatus::IfOperStatusUp)
            .flat_map(|a| a.dns_servers().to_vec())
            .collect();
        #[cfg(not(windows))]
        let addresses: Vec<IpAddr> = std::fs::read_to_string("/etc/resolv.conf")
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                (fields.next() == Some("nameserver"))
                    .then(|| fields.next()?.parse().ok())
                    .flatten()
            })
            .collect();
        let mut servers = Vec::new();
        for ip in addresses.into_iter().filter(|ip| !ip.is_unspecified()) {
            let address = SocketAddr::new(ip, 53);
            if !servers.contains(&address) && servers.len() < 32 {
                servers.push(address);
            }
        }
        Self { servers, limits }
    }
}

#[derive(Clone)]
pub struct DnsResolver {
    config: DnsConfig,
    active: Arc<AtomicUsize>,
    mdns: Option<mdns::MdnsConfig>,
    mdns_counters: Arc<mdns::Counters>,
}
impl DnsResolver {
    pub fn new(config: DnsConfig) -> Result<Self, ResolveError> {
        let l = config.limits;
        if config.servers.len() > 32
            || config
                .servers
                .iter()
                .any(|a| a.ip().is_unspecified() || a.port() == 0)
            || l.max_queries == 0
            || !(1..=128).contains(&l.max_addresses)
            || !(1..=512).contains(&l.max_records)
            || !(512..=65535).contains(&l.max_response_bytes)
            || !(1..=32).contains(&l.max_aliases)
            || !(1..=128).contains(&l.max_targets)
            || !(1..=256).contains(&l.max_service_queries)
            || !(1..=32).contains(&l.max_delegations)
            || l.timeout.is_zero()
            || l.retry_interval.is_zero()
            || l.poll_interval.is_zero()
            || l.packets_per_poll == 0
        {
            return Err(ResolveError::Limit);
        }
        Ok(Self {
            config,
            active: Arc::new(AtomicUsize::new(0)),
            mdns: None,
            mdns_counters: Arc::default(),
        })
    }
    pub fn pending(&self) -> usize {
        self.active.load(Ordering::Relaxed)
    }

    pub fn with_mdns(mut self, config: mdns::MdnsConfig) -> Result<Self, ResolveError> {
        config.validate()?;
        self.mdns = Some(config);
        Ok(self)
    }

    pub fn mdns_counts(&self) -> (usize, usize) {
        (
            self.mdns_counters.started.load(Ordering::Relaxed),
            self.mdns_counters.resolved.load(Ordering::Relaxed),
        )
    }

    pub fn mdns_diagnostics(&self) -> mdns::MdnsDiagnostics {
        self.mdns_counters.snapshot()
    }
}
impl Resolver for DnsResolver {
    fn start_mdns(
        &self,
        host: &str,
        interface: IpAddr,
        now: Instant,
        deadline: Instant,
    ) -> Result<Box<dyn Lookup>, ResolveError> {
        let config = self.mdns.ok_or(ResolveError::Unavailable)?;
        if interface != IpAddr::V4(config.interface) {
            return Err(ResolveError::Unavailable);
        }
        let query = mdns::Query::new(
            host,
            config,
            self.config.limits,
            now,
            deadline,
            self.reserve()?,
            self.mdns_counters.clone(),
        )?;
        self.mdns_counters.started.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(query))
    }
    fn start(
        &self,
        host: &str,
        family: Family,
        now: Instant,
        deadline: Instant,
    ) -> Result<Box<dyn Lookup>, ResolveError> {
        if self.config.servers.is_empty() {
            return Err(ResolveError::Unavailable);
        }
        let name = wire::name(host)?;
        let deadline = deadline.min(
            now.checked_add(self.config.limits.timeout)
                .ok_or(ResolveError::Limit)?,
        );
        if deadline <= now {
            return Err(ResolveError::Timeout);
        }
        let lease = self.reserve()?;
        let record_type = if family == Family::V4 {
            hickory_proto::rr::RecordType::A
        } else {
            hickory_proto::rr::RecordType::AAAA
        };
        let query = query::Query::new(
            self.config.clone(),
            name,
            record_type,
            true,
            now,
            deadline,
            Some(lease),
        )?;
        Ok(Box::new(address::AddressQuery {
            query,
            family,
            limit: self.config.limits.max_addresses,
        }))
    }
    fn start_server(
        &self,
        request: &ServerRequest,
        family: Family,
        now: Instant,
        deadline: Instant,
    ) -> Result<Box<dyn EndpointLookup>, ResolveError> {
        if let Some(port) = request.port {
            if port == 0 {
                return Err(ResolveError::Invalid);
            }
            return Ok(super::endpoints::address_lookup(
                self.start(&request.host, family, now, deadline)?,
                port,
            ));
        }
        if self.config.servers.is_empty() {
            return Err(ResolveError::Unavailable);
        }
        let name = wire::name(&request.host)?;
        if deadline <= now {
            return Err(ResolveError::Timeout);
        }
        Ok(Box::new(service::Cursor::new(
            self.clone(),
            request,
            name,
            family,
            now,
            deadline,
            self.reserve()?,
        )?))
    }
}
impl DnsResolver {
    fn reserve(&self) -> Result<Lease, ResolveError> {
        let mut count = self.active.load(Ordering::Acquire);
        loop {
            if count >= self.config.limits.max_queries {
                return Err(ResolveError::Limit);
            }
            match self.active.compare_exchange_weak(
                count,
                count + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Ok(Lease(self.active.clone())),
                Err(actual) => count = actual,
            }
        }
    }
}
struct Lease(Arc<AtomicUsize>);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
