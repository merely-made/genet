use std::sync::Arc;

pub(crate) static NONE: Namespaces = Namespaces {
    default: None,
    prefixes: Vec::new(),
};

/// The namespaces a style sheet declares, by the prefixes its selectors use for them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Namespaces {
    default: Option<Arc<str>>,
    prefixes: Vec<(Box<str>, Arc<str>)>,
}

impl Namespaces {
    /// Declares a namespace. Without a prefix it is the one of names that have none.
    pub fn declare(&mut self, prefix: Option<&str>, url: &str) {
        match prefix {
            Some(prefix) => {
                self.prefixes.retain(|(known, _)| &**known != prefix);
                self.prefixes.push((prefix.into(), url.into()));
            },
            None => self.default = Some(url.into()),
        }
    }

    pub(crate) fn unprefixed(&self) -> Option<Arc<str>> {
        self.default.clone()
    }

    pub(crate) fn named(&self, prefix: &str) -> Option<Arc<str>> {
        let (_, url) = self.prefixes.iter().find(|(known, _)| &**known == prefix)?;
        Some(url.clone())
    }
}
