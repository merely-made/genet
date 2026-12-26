use genet_idb::TRANSIENT_MARK;

const TOP: &str = "^top=";
const CROSS: &str = "^cross";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageKey<'a> {
    pub origin: &'a str,
    pub inside: Option<&'a str>,
}

impl<'a> StorageKey<'a> {
    #[must_use]
    pub fn read(key: &'a str) -> Self {
        let key = key.strip_suffix(TRANSIENT_MARK).unwrap_or(key);
        match key.split_once(TOP) {
            Some((origin, site)) => Self {
                origin,
                inside: Some(site),
            },
            None => Self {
                origin: key.strip_suffix(CROSS).unwrap_or(key),
                inside: None,
            },
        }
    }
}

pub(crate) fn is_transient(key: &str) -> bool {
    key.ends_with(TRANSIENT_MARK)
}
