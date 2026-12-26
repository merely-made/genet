use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaseSensitivity {
    CaseSensitive,
    AsciiCaseInsensitive,
}

impl CaseSensitivity {
    pub fn eq(self, a: &str, b: &str) -> bool {
        match self {
            Self::CaseSensitive => a == b,
            Self::AsciiCaseInsensitive => a.eq_ignore_ascii_case(b),
        }
    }

    fn contains(self, haystack: &str, needle: &str) -> bool {
        match self {
            Self::CaseSensitive => haystack.contains(needle),
            Self::AsciiCaseInsensitive => haystack
                .as_bytes()
                .windows(needle.len())
                .any(|window| window.eq_ignore_ascii_case(needle.as_bytes())),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NamespaceConstraint<'a> {
    Any,
    Specific(&'a str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttrOperator {
    Equal,
    Includes,
    DashMatch,
    Prefix,
    Substring,
    Suffix,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttrOperation<'a> {
    Exists,
    WithValue {
        operator: AttrOperator,
        case_sensitivity: CaseSensitivity,
        value: &'a str,
    },
}

impl AttrOperation<'_> {
    pub fn eval_str(&self, attribute: &str) -> bool {
        let Self::WithValue {
            operator,
            case_sensitivity: case,
            value,
        } = *self
        else {
            return true;
        };
        let boundary = |at: usize| attribute.is_char_boundary(at);
        match operator {
            AttrOperator::Equal => case.eq(attribute, value),
            AttrOperator::Prefix => {
                !value.is_empty()
                    && attribute.len() >= value.len()
                    && boundary(value.len())
                    && case.eq(&attribute[..value.len()], value)
            },
            AttrOperator::Suffix => {
                let Some(start) = attribute.len().checked_sub(value.len()) else {
                    return false;
                };
                !value.is_empty() && boundary(start) && case.eq(&attribute[start..], value)
            },
            AttrOperator::Substring => !value.is_empty() && case.contains(attribute, value),
            AttrOperator::Includes => {
                !value.is_empty()
                    && attribute
                        .split([' ', '\t', '\n', '\r', '\x0C'])
                        .any(|part| case.eq(part, value))
            },
            AttrOperator::DashMatch => {
                case.eq(attribute, value)
                    || (attribute.as_bytes().get(value.len()) == Some(&b'-')
                        && boundary(value.len())
                        && case.eq(&attribute[..value.len()], value))
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ParsedCase {
    Sensitive,
    Insensitive,
    InsensitiveInHtml,
}

/// The namespace of an attribute that a selector names.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AttributeNamespace {
    None,
    Any,
    Named(Arc<str>),
}

impl AttributeNamespace {
    pub(crate) fn constraint(&self) -> NamespaceConstraint<'_> {
        match self {
            Self::None => NamespaceConstraint::Specific(""),
            Self::Any => NamespaceConstraint::Any,
            Self::Named(url) => NamespaceConstraint::Specific(url),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub(crate) namespace: AttributeNamespace,
    pub(crate) name: Box<str>,
    pub(crate) name_lower: Box<str>,
    pub(crate) operation: Option<(AttrOperator, ParsedCase, Box<str>)>,
}

pub(crate) const HTML_CASE_INSENSITIVE_ATTRIBUTES: &[&str] = &[
    "accept",
    "accept-charset",
    "align",
    "alink",
    "axis",
    "bgcolor",
    "charset",
    "checked",
    "clear",
    "codetype",
    "color",
    "compact",
    "declare",
    "defer",
    "dir",
    "direction",
    "disabled",
    "enctype",
    "face",
    "frame",
    "hreflang",
    "http-equiv",
    "lang",
    "language",
    "link",
    "media",
    "method",
    "multiple",
    "nohref",
    "noresize",
    "noshade",
    "nowrap",
    "readonly",
    "rel",
    "rev",
    "rules",
    "scope",
    "scrolling",
    "selected",
    "shape",
    "target",
    "text",
    "type",
    "valign",
    "valuetype",
    "vlink",
];
