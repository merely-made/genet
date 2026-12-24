use document_session_api::DocumentA11yCount;
use layout_dom_api::{LayoutDom, LocalName, Namespace};

pub(super) const HTML: &str = "http://www.w3.org/1999/xhtml";

pub(super) fn attr<'a, D: LayoutDom>(dom: &'a D, node: D::NodeId, name: &str) -> Option<&'a str> {
    dom.attribute(node, &Namespace::default(), &LocalName::from(name))
}

pub(super) fn html_tag<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<&str> {
    dom.element_name(node)
        .filter(|name| name.ns.as_str() == HTML)
        .map(|name| name.local.as_str())
}

pub(super) fn aria_true<D: LayoutDom>(dom: &D, node: D::NodeId, name: &str) -> bool {
    attr(dom, node, name).is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
}

pub(super) fn flat(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// The attributes of an element that is asked for many of them.
pub(super) struct Attributes<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Attributes<'a> {
    pub(super) fn of<D: LayoutDom>(dom: &'a D, node: D::NodeId) -> Self {
        let plain = dom
            .attributes(node)
            .filter(|attribute| attribute.name.ns.as_str().is_empty());
        Self(
            plain
                .map(|attribute| (attribute.name.local.as_str(), attribute.value))
                .collect(),
        )
    }

    pub(super) fn get(&self, name: &str) -> Option<&'a str> {
        let mut known = self.0.iter();
        known.find(|(known, _)| *known == name).map(|(_, v)| *v)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// What an attribute says, its white space collapsed. An empty one says nothing.
    pub(super) fn words(&self, name: &str) -> Option<String> {
        self.get(name).map(flat).filter(|words| !words.is_empty())
    }

    /// The meaning of an attribute that takes one of a few words.
    pub(super) fn one_of<T: Copy>(&self, name: &str, words: &[(&str, T)]) -> Option<T> {
        let value = self.get(name)?.trim();
        let mut words = words.iter();
        words
            .find(|(word, _)| value.eq_ignore_ascii_case(word))
            .map(|(_, meaning)| *meaning)
    }

    pub(super) fn bool(&self, name: &str) -> Option<bool> {
        self.one_of(name, &[("true", true), ("false", false)])
    }

    pub(super) fn is_true(&self, name: &str) -> bool {
        self.bool(name) == Some(true)
    }

    pub(super) fn number(&self, name: &str) -> Option<f64> {
        let number: f64 = self.get(name)?.trim().parse().ok()?;
        number.is_finite().then_some(number)
    }

    fn integer(&self, name: &str) -> Option<i64> {
        self.get(name)?.trim().parse().ok()
    }

    /// A count, of which -1 says that nobody knows it.
    pub(super) fn count(&self, name: &str) -> Option<DocumentA11yCount> {
        match self.integer(name)? {
            -1 => Some(DocumentA11yCount::Unknown),
            count if count >= 0 => Some(DocumentA11yCount::Known(clamped(count))),
            _ => None,
        }
    }

    pub(super) fn set_size(&self) -> Option<DocumentA11yCount> {
        match self.integer("aria-setsize")? {
            -1 => Some(DocumentA11yCount::Unknown),
            size => Some(DocumentA11yCount::Known(clamped(size.max(1)))),
        }
    }

    /// An index, which counts from one.
    pub(super) fn index(&self, name: &str) -> Option<u32> {
        self.integer(name).filter(|index| *index >= 1).map(clamped)
    }

    /// A level or a place, which counts from one. Anything lower stands for one.
    pub(super) fn place(&self, name: &str) -> Option<u32> {
        self.integer(name).map(|place| clamped(place.max(1)))
    }

    pub(super) fn span(&self, name: &str) -> Option<u32> {
        self.integer(name)
            .filter(|span| *span >= 0)
            .map(|span| clamped(span.max(1)))
    }

    pub(super) fn has_tabindex(&self) -> bool {
        self.integer("tabindex").is_some()
    }
}

fn clamped(number: i64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}
