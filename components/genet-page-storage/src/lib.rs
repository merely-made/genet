mod area;
mod areas;
#[cfg(all(feature = "redb", not(target_arch = "wasm32")))]
mod file;
#[cfg_attr(
    not(all(feature = "redb", not(target_arch = "wasm32"))),
    allow(dead_code)
)]
mod keeper;
mod key;

use std::collections::BTreeMap;
#[cfg(all(feature = "redb", not(target_arch = "wasm32")))]
use std::path::Path;
use std::sync::Arc;

pub use area::{Full, Text};
pub use areas::{Areas, Change, DocumentId, Kind};
pub use genet_host_api::WindowId;
use genet_idb::IdbService;
pub use genet_idb::Wake;
pub use keeper::Size;
pub use key::StorageKey;

#[cfg(all(feature = "redb", not(target_arch = "wasm32")))]
const FILE: &str = "pages.redb";
#[cfg(all(feature = "redb", not(target_arch = "wasm32")))]
const READ_CACHE: usize = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub local: usize,
    pub session: usize,
    pub databases: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            local: 5 << 20,
            session: 5 << 20,
            databases: 2 << 30,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub local: Size,
    pub databases: u64,
}

impl Held {
    #[must_use]
    pub fn bytes(self) -> u64 {
        self.databases + 2 * self.local.units as u64
    }
}

#[derive(Clone)]
pub struct PageStorage {
    limits: Limits,
    areas: Areas,
    databases: IdbService,
}

impl Default for PageStorage {
    fn default() -> Self {
        Self::in_memory(Limits::default())
    }
}

impl PageStorage {
    #[must_use]
    pub fn in_memory(limits: Limits) -> Self {
        Self {
            limits,
            areas: Areas::new(limits, None),
            databases: IdbService::default().with_limit(limits.databases),
        }
    }

    /// # Errors
    ///
    /// Fails when the folder can't be made, or when its file is damaged or held by another program.
    #[cfg(all(feature = "redb", not(target_arch = "wasm32")))]
    pub fn open(folder: &Path, limits: Limits) -> Result<Self, String> {
        let said = |error: &dyn std::fmt::Display| error.to_string();
        std::fs::create_dir_all(folder).map_err(|error| said(&error))?;
        let file = redb::Builder::new()
            .set_cache_size(READ_CACHE)
            .create(folder.join(FILE))
            .map_err(|error| said(&error))?;
        let file = Arc::new(file);
        let keeper = keeper::Keeper::new(Box::new(file::AreaFile(file.clone())))
            .map_err(|error| said(&error))?;
        let databases = genet_idb::redb_store::RedbProvider::sharing(file);
        Ok(Self {
            limits,
            areas: Areas::new(limits, Some(keeper)),
            databases: IdbService::new(Box::new(databases)).with_limit(limits.databases),
        })
    }

    #[must_use]
    pub fn areas(&self) -> &Areas {
        &self.areas
    }

    #[must_use]
    pub fn databases(&self) -> &IdbService {
        &self.databases
    }

    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    #[must_use]
    pub fn changes(&self) -> u64 {
        self.areas.changes() + self.databases.changes()
    }

    /// # Errors
    ///
    /// Fails when the databases' file can't be read.
    pub fn held(&self) -> Result<BTreeMap<Arc<str>, Held>, String> {
        let mut held = BTreeMap::<_, Held>::new();
        for (key, local) in self.areas.sizes() {
            held.entry(key).or_default().local = local;
        }
        let databases = self
            .databases
            .sizes(None)
            .map_err(|error| error.to_string())?;
        for (key, bytes) in databases {
            held.entry(key.into()).or_default().databases = bytes;
        }
        Ok(held)
    }

    /// # Errors
    ///
    /// Fails when the databases' file can't be read.
    pub fn held_by(&self, key: &str) -> Result<Held, String> {
        let databases = self
            .databases
            .sizes(Some(key))
            .map_err(|error| error.to_string())?;
        Ok(Held {
            local: self.areas.size(key),
            databases: databases.into_values().sum(),
        })
    }

    /// # Errors
    ///
    /// Fails when the databases' file can't be changed. Pages see everything gone either way.
    pub fn forget(&self, wanted: impl Fn(StorageKey<'_>) -> bool) -> Result<(), String> {
        self.areas.forget(&wanted);
        self.databases
            .forget(|key| wanted(StorageKey::read(key)))
            .map_err(|error| error.to_string())
    }

    pub fn flush(&self) {
        self.areas.flush();
    }
}

#[cfg(test)]
mod tests;
