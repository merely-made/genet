use std::fmt;
use std::str::FromStr;

use sha2::{Digest as _, Sha256};
use url::Url;

use super::{CacheKey, site_of};

const MARK: usize = 4;
const LENGTH: usize = 32;

type Mark = [u8; MARK];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct EntryName([u8; LENGTH]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePart {
    Site(Mark),
    Host { host: Mark, visited: Mark },
}

impl CachePart {
    pub fn site(site: &str) -> Self {
        Self::Site(mark(domain_of(site)))
    }

    pub fn host(host: &str, visited: &str) -> Self {
        Self::Host {
            host: mark(host),
            visited: mark(domain_of(visited)),
        }
    }

    pub(super) fn holds(self, name: &EntryName) -> bool {
        match self {
            Self::Site(site) => name.visited() == site || name.domain() == site,
            Self::Host { host, visited } => name.host() == host && name.visited() == visited,
        }
    }
}

impl EntryName {
    pub(super) fn of(key: &CacheKey) -> Self {
        let mut hash = Sha256::new();
        for text in [&key.site, &key.url] {
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text.as_bytes());
        }
        hash.update([u8::from(key.frame), u8::from(key.credentials)]);
        let mut out = [0; LENGTH];
        out.copy_from_slice(hash.finalize().as_slice());
        let url = Url::parse(&key.url).ok();
        let site = url.as_ref().and_then(site_of).unwrap_or_default();
        let host = url.as_ref().and_then(Url::host_str).unwrap_or_default();
        for (at, text) in [domain_of(&key.site), domain_of(&site), host]
            .into_iter()
            .enumerate()
        {
            out[at * MARK..][..MARK].copy_from_slice(&mark(text));
        }
        Self(out)
    }

    fn visited(&self) -> Mark {
        self.at(0)
    }

    fn domain(&self) -> Mark {
        self.at(1)
    }

    fn host(&self) -> Mark {
        self.at(2)
    }

    fn at(&self, place: usize) -> Mark {
        let mut out = Mark::default();
        out.copy_from_slice(&self.0[place * MARK..][..MARK]);
        out
    }
}

impl fmt::Display for EntryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl FromStr for EntryName {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let digits = text.as_bytes();
        if digits.len() != LENGTH * 2 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(());
        }
        let mut out = [0; LENGTH];
        for (at, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[at * 2..][..2], 16).map_err(|_| ())?;
        }
        Ok(Self(out))
    }
}

fn mark(text: &str) -> Mark {
    let hash = Sha256::digest(text.to_ascii_lowercase().as_bytes());
    let mut out = Mark::default();
    out.copy_from_slice(&hash.as_slice()[..MARK]);
    out
}

pub(crate) fn domain_of(site: &str) -> &str {
    site.split_once("://").map_or(site, |(_, name)| name)
}
