use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use url::Url;

mod directives;
#[cfg(not(target_arch = "wasm32"))]
mod disk;
mod memory;
mod name;
mod range;
pub(crate) mod rules;
mod variants;

#[cfg(not(target_arch = "wasm32"))]
pub use disk::DiskHttpCache;
pub use memory::InMemoryHttpCache;
pub use name::CachePart;
use name::EntryName;
pub(crate) use name::domain_of;
pub(crate) use range::part_of;
pub(crate) use variants::{choose, vary_of};

pub type Fingerprint = [u8; 16];

pub type CacheFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CacheKey {
    pub site: String,
    pub url: String,
    pub frame: bool,
    pub credentials: bool,
}

impl CacheKey {
    pub fn new(site: String, url: &Url, frame: bool, credentials: bool) -> Self {
        let mut url = url.clone();
        url.set_fragment(None);
        Self {
            site,
            url: url.into(),
            frame,
            credentials,
        }
    }

    fn name(&self) -> EntryName {
        EntryName::of(self)
    }

    pub(crate) fn siblings(&self) -> impl Iterator<Item = Self> + '_ {
        [(false, false), (false, true), (true, false), (true, true)]
            .into_iter()
            .map(|(frame, credentials)| Self {
                frame,
                credentials,
                ..self.clone()
            })
    }
}

pub(crate) fn fingerprint(bytes: &[u8]) -> Fingerprint {
    cut(Sha256::digest(bytes).as_slice())
}

fn cut(hash: &[u8]) -> Fingerprint {
    let mut out = Fingerprint::default();
    let kept = out.len();
    out.copy_from_slice(&hash[..kept]);
    out
}

pub fn site_of(url: &Url) -> Option<String> {
    Some(format!("{}://{}", url.scheme(), registrable_domain(url)?))
}

pub fn registrable_domain(url: &Url) -> Option<String> {
    Some(registrable(&url.host()?))
}

pub(crate) fn registrable<Name: AsRef<str>>(host: &url::Host<Name>) -> String {
    match host {
        url::Host::Domain(name) => {
            let name = name.as_ref();
            let mut domain = psl::domain_str(name).unwrap_or(name).to_ascii_lowercase();
            if name.ends_with('.') && !domain.ends_with('.') {
                domain.push('.');
            }
            domain
        },
        url::Host::Ipv4(address) => address.to_string(),
        url::Host::Ipv6(address) => format!("[{address}]"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Bytes,
    pub vary: Vec<(String, Option<Fingerprint>)>,
    pub received_at: SystemTime,
    pub initial_age: Duration,
}

impl StoredResponse {
    pub(crate) fn weight(&self) -> u64 {
        let headers: usize = self.headers.iter().map(|(k, v)| k.len() + v.len()).sum();
        (self.body.len() + headers) as u64
    }
}

pub trait HttpCache: Send + Sync {
    fn enabled(&self) -> bool {
        true
    }
    fn get<'a>(&'a self, key: &'a CacheKey) -> CacheFuture<'a, Vec<StoredResponse>>;
    fn put(&self, key: &CacheKey, response: StoredResponse);
    fn remove(&self, key: &CacheKey);
    fn forget(&self, part: CachePart);
    fn clear(&self);
    fn bytes(&self) -> u64 {
        0
    }
}

impl<T: HttpCache + ?Sized> HttpCache for Arc<T> {
    fn enabled(&self) -> bool {
        (**self).enabled()
    }
    fn get<'a>(&'a self, key: &'a CacheKey) -> CacheFuture<'a, Vec<StoredResponse>> {
        (**self).get(key)
    }
    fn put(&self, key: &CacheKey, response: StoredResponse) {
        (**self).put(key, response);
    }
    fn remove(&self, key: &CacheKey) {
        (**self).remove(key);
    }
    fn forget(&self, part: CachePart) {
        (**self).forget(part);
    }
    fn clear(&self) {
        (**self).clear();
    }
    fn bytes(&self) -> u64 {
        (**self).bytes()
    }
}

pub struct NoHttpCache;

impl HttpCache for NoHttpCache {
    fn enabled(&self) -> bool {
        false
    }
    fn get<'a>(&'a self, _key: &'a CacheKey) -> CacheFuture<'a, Vec<StoredResponse>> {
        Box::pin(std::future::ready(Vec::new()))
    }
    fn put(&self, _key: &CacheKey, _response: StoredResponse) {}
    fn remove(&self, _key: &CacheKey) {}
    fn forget(&self, _part: CachePart) {}
    fn clear(&self) {}
}

fn room_after_clearing(limit: u64) -> u64 {
    limit - limit / 10
}

pub(crate) fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub(crate) fn lines<'a>(
    headers: &'a [(String, String)],
    name: &'a str,
) -> impl Iterator<Item = &'a str> {
    headers
        .iter()
        .filter(move |(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub(crate) fn members<'a>(
    headers: &'a [(String, String)],
    name: &'a str,
) -> impl Iterator<Item = &'a str> {
    lines(headers, name)
        .flat_map(|line| line.split(','))
        .map(str::trim)
        .filter(|member| !member.is_empty())
}

#[cfg(test)]
mod tests;
