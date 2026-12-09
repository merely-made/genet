/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! The storage key a global keeps its databases under: its origin as storage
//! spells it, partitioned by top-level site. `file:` pages get a key by the
//! runtime's [`FileStorage`] setting; any other opaque origin has none. A
//! partition under an opaque top-level page is unique to that page and lives
//! in memory only ([`genet_idb::TRANSIENT_MARK`]).

use std::sync::atomic::{AtomicU64, Ordering};

use browsing_context_api::Origin;
use script_engine_api::RealmId;

use crate::SharedHost;

/// How a framed global's storage key relates to the page around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoragePartitioning {
    /// Keyed by origin and top-level site, with a mark for a cross-site
    /// ancestor, so a third-party frame cannot see what its origin stored as
    /// a first party (what Chrome, Firefox and Safari ship).
    #[default]
    ByTopLevelSite,
    /// Keyed by origin alone, wherever the global is framed.
    ByOrigin,
}

/// Whether `file:` pages, whose origin HTML leaves to the browser, get
/// storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileStorage {
    /// Every local file shares one storage key.
    #[default]
    Shared,
    /// Each file (its URL without query or fragment) has its own key.
    PerFile,
    /// Local files are opaque origins: no storage.
    Refused,
}

/// Mints the per-runtime half of an opaque partition's name, so runtimes
/// sharing one service never share one.
#[derive(Debug)]
pub(crate) struct PartitionNonce(u64);

impl Default for PartitionNonce {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        PartitionNonce(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What the key reads from the runtime.
struct Policy {
    partitioning: StoragePartitioning,
    files: FileStorage,
    nonce: u64,
}

/// A document's origin and the URL that minted it.
struct Document {
    origin: Origin,
    url: String,
}

/// `origin` as a storage key spells it; `None` for an opaque origin that is
/// not a permitted local file.
fn spelling(document: &Document, files: FileStorage) -> Option<String> {
    match document.origin {
        Origin::Tuple { .. } => Some(document.origin.serialize()),
        Origin::Opaque(_) => file_spelling(&document.url, files),
    }
}

fn file_spelling(url: &str, files: FileStorage) -> Option<String> {
    let mut url = url::Url::parse(url).ok().filter(|u| u.scheme() == "file")?;
    match files {
        FileStorage::Refused => None,
        FileStorage::Shared => Some("file://".to_owned()),
        FileStorage::PerFile => {
            url.set_query(None);
            url.set_fragment(None);
            Some(url.into())
        },
    }
}

/// The site of a spelled origin: its scheme and registrable domain. Every
/// local file is one site.
fn site(origin: &str) -> String {
    let Ok(url) = url::Url::parse(origin) else {
        return origin.to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    let domain = psl::domain_str(host).unwrap_or(host);
    format!("{}://{domain}", url.scheme())
}

/// The key for a global whose document is `chain[0]` and whose ancestors
/// follow it, top-level last.
fn key(chain: &[Document], policy: &Policy) -> Option<String> {
    let own = spelling(chain.first()?, policy.files)?;
    let top = chain.last()?;
    if chain.len() == 1 || policy.partitioning == StoragePartitioning::ByOrigin {
        return Some(own);
    }
    let Some(top_spelling) = spelling(top, policy.files) else {
        let serial = match top.origin {
            Origin::Opaque(serial) => serial,
            Origin::Tuple { .. } => 0,
        };
        let mark = genet_idb::TRANSIENT_MARK;
        return Some(format!("{own}^top=opaque:{}.{serial}{mark}", policy.nonce));
    };
    let own_site = site(&own);
    let top_site = site(&top_spelling);
    let cross = |d: &Document| spelling(d, policy.files).is_none_or(|s| site(&s) != own_site);
    Some(if top_site != own_site {
        format!("{own}^top={top_site}")
    } else if chain[1..].iter().any(cross) {
        format!("{own}^cross")
    } else {
        own
    })
}

/// A blank or `srcdoc` document holding an opaque origin it inherited takes
/// the URL of the ancestor that minted it, so a `file:` page's frame shares
/// its storage.
fn minted(mut chain: Vec<Document>) -> Vec<Document> {
    for i in 0..chain.len() {
        if matches!(chain[i].origin, Origin::Opaque(_)) && chain[i].url.starts_with("about:") {
            let found = chain[i + 1..]
                .iter()
                .find(|d| d.origin == chain[i].origin && !d.url.starts_with("about:"))
                .map(|d| d.url.clone());
            if let Some(url) = found {
                chain[i].url = url;
            }
        }
    }
    chain
}

/// The storage key of the global `realm`, which `host` belongs to; `None`
/// when its origin is opaque.
pub(super) fn storage_key_of(host: &SharedHost, realm: RealmId) -> Option<String> {
    let state = host.borrow();
    let Some(agent) = state.agent.upgrade() else {
        return base_url_key(state.base_url.as_deref(), FileStorage::default());
    };
    let agent = agent.borrow();
    let policy = Policy {
        partitioning: agent.storage_partitioning,
        files: agent.file_storage,
        nonce: agent.partition_nonce.0,
    };
    let frames = &agent.frames;
    let (Some(tree), Some(id)) = (frames.tree.as_ref(), frames.context_of(realm)) else {
        // No context: a destroyed one keeps its last origin, a page without a
        // tree its base URL.
        return match frames.environment_origin(realm) {
            Some(origin) => Some(origin).filter(|o| o != "null"),
            None => base_url_key(state.base_url.as_deref(), policy.files),
        };
    };
    let chain = std::iter::successors(Some(id), |&id| tree.get(id)?.parent())
        .filter_map(|id| tree.get(id))
        .map(|context| Document {
            origin: context.document().origin.clone(),
            url: context.document().url.clone(),
        })
        .collect();
    key(&minted(chain), &policy)
}

/// The key of a global known only by its base URL (no browsing context).
pub(super) fn base_url_key(base_url: Option<&str>, files: FileStorage) -> Option<String> {
    let url = url::Url::parse(base_url?).ok()?;
    let document = Document {
        origin: Origin::of_url(url.as_str(), 0),
        url: url.into(),
    };
    spelling(&document, files)
}

#[cfg(test)]
#[path = "storage_key_tests.rs"]
mod tests;
