use std::sync::atomic::{AtomicU64, Ordering};

use browsing_context_api::Origin;
use script_engine_api::RealmId;

use crate::SharedHost;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoragePartitioning {
    #[default]
    ByTopLevelSite,
    ByOrigin,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileStorage {
    #[default]
    Shared,
    PerFile,
    Refused,
}

#[derive(Debug)]
pub(crate) struct PartitionNonce(u64);

impl PartitionNonce {
    pub(crate) fn number(&self) -> u64 {
        self.0
    }
}

impl Default for PartitionNonce {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        PartitionNonce(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

struct Policy {
    partitioning: StoragePartitioning,
    files: FileStorage,
    nonce: u64,
}

struct Document {
    origin: Origin,
    url: String,
}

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

pub(crate) fn site(origin: &str) -> String {
    let Ok(url) = url::Url::parse(origin) else {
        return origin.to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    let domain = psl::domain_str(host).unwrap_or(host);
    format!("{}://{domain}", url.scheme())
}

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

pub(super) fn storage_key_of(host: &SharedHost, realm: RealmId) -> Option<String> {
    let state = host.borrow();
    let Some(agent) = state.agent.upgrade() else {
        return base_url_key(state.base_url.as_deref(), FileStorage::default());
    };
    let agent = agent.borrow();
    let policy = Policy {
        partitioning: agent.storage_partitioning,
        files: agent.file_storage,
        nonce: agent.partition_nonce.number(),
    };
    let frames = &agent.frames;
    let (Some(tree), Some(id)) = (frames.tree.as_ref(), frames.context_of(realm)) else {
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
