mod controls;
mod direction;
mod forms;
mod language;

pub use controls::{
    FormControl, MeterLevel, Tick, color_well, control_label, option_label, select_options,
};
pub use direction::TextDirection;
pub(crate) use forms::labeled_control;
pub use language::{element_language, language_matches};

use crate::{LayoutDom, NodeKind};

const HTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

macro_rules! element_states {
    ($($state:ident $name:literal),* $(,)?) => {
        /// What a selector can ask about an element that its document alone can answer.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum ElementState {
            $($state),*
        }

        impl ElementState {
            pub fn parse(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$state),)*
                    "-webkit-any-link" => Some(Self::AnyLink),
                    "-webkit-autofill" => Some(Self::Autofill),
                    "-webkit-full-screen" => Some(Self::Fullscreen),
                    _ => None,
                }
            }

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$state => $name),*
                }
            }
        }
    };
}

element_states! {
    AnyLink "any-link",
    Link "link",
    Visited "visited",
    Enabled "enabled",
    Disabled "disabled",
    Checked "checked",
    Indeterminate "indeterminate",
    Default "default",
    Required "required",
    Optional "optional",
    Valid "valid",
    Invalid "invalid",
    UserValid "user-valid",
    UserInvalid "user-invalid",
    InRange "in-range",
    OutOfRange "out-of-range",
    ReadOnly "read-only",
    ReadWrite "read-write",
    PlaceholderShown "placeholder-shown",
    Autofill "autofill",
    Open "open",
    PopoverOpen "popover-open",
    Modal "modal",
    Fullscreen "fullscreen",
    Defined "defined",
    Heading "heading",
}

impl ElementState {
    pub fn holds<D: LayoutDom + ?Sized>(self, dom: &D, id: D::NodeId) -> bool {
        if let Some(known) = dom.element_state(id, self) {
            return known;
        }
        let Some(name) = dom.element_name(id) else {
            return false;
        };
        let (namespace, name) = (name.ns.as_str(), name.local.as_str());
        if matches!(self, Self::AnyLink | Self::Link) {
            return is_link(dom, id, namespace, name);
        }
        if namespace != HTML {
            return self == Self::Defined;
        }
        match self {
            Self::AnyLink
            | Self::Link
            | Self::Visited
            | Self::Autofill
            | Self::PopoverOpen
            | Self::Modal
            | Self::Fullscreen
            | Self::InRange
            | Self::OutOfRange => false,
            Self::Enabled => forms::is_disabled(dom, id, name) == Some(false),
            Self::Disabled => forms::is_disabled(dom, id, name) == Some(true),
            Self::Checked => forms::is_checked(dom, id, name),
            Self::Indeterminate => forms::is_indeterminate(dom, id, name),
            Self::Default => forms::is_default(dom, id, name),
            Self::Required => forms::is_required(dom, id, name) == Some(true),
            Self::Optional => forms::is_required(dom, id, name) == Some(false),
            Self::Valid => forms::validity(dom, id, name).is_some_and(|is| is.valid),
            Self::Invalid => forms::validity(dom, id, name).is_some_and(|is| !is.valid),
            Self::UserValid => {
                forms::validity(dom, id, name).is_some_and(|is| is.by_user && is.valid)
            },
            Self::UserInvalid => {
                forms::validity(dom, id, name).is_some_and(|is| is.by_user && !is.valid)
            },
            Self::ReadWrite => forms::is_alterable(dom, id, name),
            Self::ReadOnly => !forms::is_alterable(dom, id, name),
            Self::PlaceholderShown => forms::shows_placeholder(dom, id, name),
            Self::Open => matches!(name, "details" | "dialog") && has(dom, id, "open"),
            Self::Defined => !crate::is_valid_custom_element_local_name(name),
            Self::Heading => rank(name).is_some(),
        }
    }
}

/// The level of a heading, from 1 to 9.
pub fn heading_level<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<u32> {
    let mut level = rank(html_name(dom, id)?)?;
    let mut at = Some(id);
    while let Some(element) = at {
        if html_name(dom, element).is_some() {
            let offset = attribute(dom, element, "headingoffset").and_then(whole_number);
            level = level.saturating_add(offset.unwrap_or(0));
            if has(dom, element, "headingreset") {
                break;
            }
        }
        at = parent_or_host(dom, element);
    }
    Some(level.min(9))
}

fn rank(name: &str) -> Option<u32> {
    match name {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn whole_number(text: &str) -> Option<u32> {
    let text = text.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let text = text.strip_prefix('+').unwrap_or(text);
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let digits = &text[..end];
    (!digits.is_empty()).then(|| digits.parse().unwrap_or(u32::MAX))
}

fn is_link<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, namespace: &str, name: &str) -> bool {
    match (namespace, name) {
        (HTML, "a" | "area") => has(dom, id, "href"),
        (SVG, "a") => dom.attributes(id).any(|attribute| {
            attribute.name.local.as_str() == "href"
                && matches!(attribute.name.ns.as_str(), "" | XLINK)
        }),
        _ => false,
    }
}

fn html_name<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<&str> {
    let name = dom.element_name(id)?;
    (name.ns.as_str() == HTML).then_some(name.local.as_str())
}

fn attribute<'a, D: LayoutDom + ?Sized>(dom: &'a D, id: D::NodeId, name: &str) -> Option<&'a str> {
    dom.attributes(id).find_map(|attribute| {
        (attribute.name.ns.is_empty() && attribute.name.local.as_str() == name)
            .then_some(attribute.value)
    })
}

fn has<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> bool {
    attribute(dom, id, name).is_some()
}

fn parent_or_host<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<D::NodeId> {
    let parent = dom.parent(id)?;
    match dom.kind(parent) {
        NodeKind::ShadowRoot => dom.shadow_host(parent),
        NodeKind::Element => Some(parent),
        _ => None,
    }
}

fn ancestors<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> impl Iterator<Item = D::NodeId> {
    std::iter::successors(dom.parent(id), |&at| dom.parent(at))
}

fn descendants<D: LayoutDom + ?Sized>(dom: &D, root: D::NodeId) -> impl Iterator<Item = D::NodeId> {
    let mut waiting: Vec<_> = dom.dom_children(root).collect();
    waiting.reverse();
    std::iter::from_fn(move || {
        let id = waiting.pop()?;
        let from = waiting.len();
        waiting.extend(dom.dom_children(id));
        waiting[from..].reverse();
        Some(id)
    })
}
