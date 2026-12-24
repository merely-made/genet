//! What HTML's elements are without being told, after the HTML Accessibility API Mappings.
use document_session_api::DocumentA11yRole as Role;
use layout_dom_api::{LayoutDom, NodeKind};

use super::attributes::{attr, tag};
use super::controls::{input_kind, is_focusable};
use super::grid::{html_non_negative, native_cell_role, native_row_role, native_section_role};
use super::roles::explicit_role;

/// Where an element lies, which decides what some elements are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    /// The nearest element around it that is something is a list.
    pub(super) list: bool,
    /// An article, an aside, a navigation or a section lies around it.
    pub(super) section: bool,
    pub(super) main: bool,
}

impl Place {
    /// The place of what lies in an element of this role.
    pub(super) fn within<D: LayoutDom>(self, dom: &D, node: D::NodeId, role: Role) -> Self {
        let tag = tag(dom, node);
        Self {
            list: match role {
                Role::Unknown => self.list,
                role => role == Role::List,
            },
            section: self.section
                || matches!(tag, Some("article" | "aside" | "nav" | "section"))
                || matches!(
                    role,
                    Role::Article | Role::Complementary | Role::Navigation | Role::Region
                ),
            main: self.main || tag == Some("main") || role == Role::Main,
        }
    }
}

/// The role that an element has by itself. Some are nothing without a name of their own.
pub(super) fn native_role<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    place: Place,
    named: bool,
) -> Role {
    match dom.kind(node) {
        NodeKind::Document => return Role::Window,
        NodeKind::Element => {},
        _ => return Role::Unknown,
    }
    let has = |name| attr(dom, node, name).is_some();
    let nested = place.section || place.main;
    match tag(dom, node).unwrap_or_default() {
        "a" | "area" if has("href") => Role::Link,
        "address" | "details" | "fieldset" | "hgroup" | "optgroup" => Role::Group,
        "article" => Role::Article,
        "aside" if named || !place.section => Role::Complementary,
        "blockquote" => Role::Blockquote,
        "button" => Role::Button,
        "caption" | "figcaption" => Role::Caption,
        "code" => Role::Code,
        "datalist" => Role::ListBox,
        "dd" => Role::Definition,
        "del" | "s" => Role::Deletion,
        "dfn" | "dt" => Role::Term,
        "dialog" => Role::Dialog,
        "dir" | "dl" | "menu" | "ol" | "ul" => Role::List,
        "em" => Role::Emphasis,
        "figure" => Role::Figure,
        "footer" if nested => Role::SectionFooter,
        "footer" => Role::ContentInfo,
        "form" if named => Role::Form,
        "h1" => Role::Heading { level: 1 },
        "h2" => Role::Heading { level: 2 },
        "h3" => Role::Heading { level: 3 },
        "h4" => Role::Heading { level: 4 },
        "h5" => Role::Heading { level: 5 },
        "h6" => Role::Heading { level: 6 },
        "header" if nested => Role::SectionHeader,
        "header" => Role::Banner,
        "hr" if !parent_is(dom, node, &["select", "optgroup"]) => Role::Splitter,
        "html" => Role::Document,
        // An empty `alt` says that there is nothing to know about it.
        "img" if named || attr(dom, node, "alt").is_none_or(|alt| !alt.trim().is_empty()) => {
            Role::Image
        },
        "input" => input_role(dom, node),
        "ins" => Role::Insertion,
        "li" if place.list => Role::ListItem,
        "main" => Role::Main,
        "mark" => Role::Mark,
        "math" => Role::Math,
        "meter" => Role::Meter,
        "nav" => Role::Navigation,
        "option" => Role::ListBoxOption,
        "output" => Role::Status,
        "p" => Role::Paragraph,
        "progress" => Role::ProgressIndicator,
        "search" => Role::Search,
        "section" if named => Role::Region,
        "select" if has("multiple") || shows_several(dom, node) => Role::ListBox,
        "select" => Role::ComboBox,
        "strong" => Role::Strong,
        "sub" => Role::Subscript,
        "summary" if is_first_in(dom, node, "details") => Role::Button,
        "sup" => Role::Superscript,
        "table" => Role::Table,
        "tbody" | "tfoot" | "thead" => native_section_role(dom, node),
        "td" | "th" => native_cell_role(dom, node),
        "textarea" => Role::TextField,
        "time" => Role::Time,
        "tr" => native_row_role(dom, node),
        _ => Role::Unknown,
    }
}

fn input_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> Role {
    let has = |name| attr(dom, node, name).is_some();
    match input_kind(dom, node).unwrap_or_default() {
        "button" | "file" | "image" | "reset" | "submit" => Role::Button,
        "checkbox" if has("switch") => Role::Switch,
        "checkbox" => Role::CheckBox,
        "hidden" => Role::Unknown,
        "number" => Role::SpinButton,
        "radio" => Role::RadioButton,
        "range" => Role::Slider,
        "email" | "search" | "tel" | "text" | "url" if has("list") => Role::ComboBox,
        "search" => Role::SearchBox,
        _ => Role::TextField,
    }
}

fn shows_several<D: LayoutDom>(dom: &D, select: D::NodeId) -> bool {
    let size = attr(dom, select, "size").and_then(html_non_negative);
    size.is_some_and(|size| size > 1)
}

fn parent_is<D: LayoutDom>(dom: &D, node: D::NodeId, tags: &[&str]) -> bool {
    let parent = dom.parent(node).and_then(|parent| tag(dom, parent));
    parent.is_some_and(|parent| tags.contains(&parent))
}

/// Whether a node is the first of its kind in such an element.
pub(super) fn is_first_in<D: LayoutDom>(dom: &D, node: D::NodeId, holder: &str) -> bool {
    let holder = dom
        .parent(node)
        .filter(|parent| tag(dom, *parent) == Some(holder));
    holder.is_some_and(|holder| {
        let mut children = dom.dom_children(holder);
        children.find(|child| tag(dom, *child) == tag(dom, node)) == Some(node)
    })
}

/// What an element is that has no role: a group if something is done with it as a whole.
pub(super) fn least_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> Role {
    let has = |name| attr(dom, node, name).is_some();
    let dragged = || {
        attr(dom, node, "draggable")
            .is_some_and(|draggable| !draggable.eq_ignore_ascii_case("false"))
    };
    if dom.kind(node) == NodeKind::Element && (has("autofocus") || has("popover") || dragged()) {
        Role::Group
    } else {
        Role::Unknown
    }
}

/// What ARIA lets an author say about any element, but for hiding it.
const GLOBAL: &[&str] = &[
    "aria-atomic",
    "aria-braillelabel",
    "aria-brailleroledescription",
    "aria-busy",
    "aria-controls",
    "aria-current",
    "aria-describedby",
    "aria-description",
    "aria-details",
    "aria-disabled",
    "aria-dropeffect",
    "aria-errormessage",
    "aria-flowto",
    "aria-grabbed",
    "aria-haspopup",
    "aria-invalid",
    "aria-keyshortcuts",
    "aria-label",
    "aria-labelledby",
    "aria-live",
    "aria-owns",
    "aria-relevant",
    "aria-roledescription",
];

/// Whether an element keeps its own role when its author gives it none.
pub(super) fn keeps_its_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    is_focusable(dom, node)
        || dom.attributes(node).any(|attribute| {
            attribute.name.ns.as_str().is_empty()
                && GLOBAL.contains(&attribute.name.local.as_str())
                && !attribute.value.trim().is_empty()
        })
}

/// Whether an element only marks up words, which can be read without it.
pub(super) fn marks_up_words<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    matches!(
        tag(dom, node),
        Some(
            "code"
                | "del"
                | "dfn"
                | "em"
                | "ins"
                | "mark"
                | "s"
                | "strong"
                | "sub"
                | "sup"
                | "time"
        )
    ) && explicit_role(dom, node).is_none()
}
