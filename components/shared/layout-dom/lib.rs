#![deny(unsafe_code)]

mod focus;
mod fragment;
mod pointer;
mod scroll;
mod states;
mod style_owners;

pub use focus::{PageFocus, flat_parent};
pub use fragment::fragment_target;
pub use pointer::PagePointer;
pub use scroll::ScrollPlace;
pub use states::{
    ElementState, FormControl, MeterLevel, TextDirection, Tick, color_well, control_label,
    element_language, heading_level, language_matches, option_label, select_options,
};
pub use style_owners::{changed_sheet_owners, is_css_type, is_style, links_a_sheet};

use std::fmt::Debug;
use std::hash::Hash;
use std::ops::ControlFlow;

#[cfg(feature = "capture")]
use markup5ever::Prefix;
pub use markup5ever::interface::QuirksMode;
pub use markup5ever::{LocalName, Namespace, QualName};
#[cfg(feature = "capture")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub struct FormControlState {
    pub value: String,
    pub dirty_value: bool,
    pub checked: bool,
    pub dirty_checkedness: bool,
    pub selection_start: Option<u32>,
    pub selection_end: Option<u32>,
    pub selection_direction: SelectionDirection,
    pub custom_validity_message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub struct FormControlInteractionState {
    pub user_validity: bool,
    pub last_change_by_user: bool,
    pub user_edit_pending: bool,
    pub user_edit_initial_value: Option<String>,
    pub bad_input: bool,
    pub draft_value: Option<String>,
    pub draft_selection_start: Option<u32>,
    pub draft_selection_end: Option<u32>,
    pub draft_selection_direction: SelectionDirection,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub struct FormControlEditingValue {
    pub value: String,
    pub selection_start: Option<u32>,
    pub selection_end: Option<u32>,
    pub selection_direction: SelectionDirection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub struct ValidityState {
    pub value_missing: bool,
    pub type_mismatch: bool,
    pub pattern_mismatch: bool,
    pub too_long: bool,
    pub too_short: bool,
    pub range_underflow: bool,
    pub range_overflow: bool,
    pub step_mismatch: bool,
    pub bad_input: bool,
    pub custom_error: bool,
}

impl ValidityState {
    pub fn valid(self) -> bool {
        !(self.value_missing
            || self.type_mismatch
            || self.pattern_mismatch
            || self.too_long
            || self.too_short
            || self.range_underflow
            || self.range_overflow
            || self.step_mismatch
            || self.bad_input
            || self.custom_error)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub struct FormControlValidity {
    pub flags: ValidityState,
    pub will_validate: bool,
    pub user_validity: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub struct SelectOptionState {
    pub selected: bool,
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "capture", derive(Serialize, Deserialize))]
pub enum SelectionDirection {
    #[default]
    None,
    Forward,
    Backward,
}

pub trait LayoutDom {
    type NodeId: Copy + Eq + Hash + Debug + 'static;

    fn form_control_state(&self, _id: Self::NodeId) -> Option<FormControlState> {
        None
    }

    fn form_control_interaction_state(
        &self,
        _id: Self::NodeId,
    ) -> Option<FormControlInteractionState> {
        None
    }

    fn form_control_editing_value(&self, id: Self::NodeId) -> Option<FormControlEditingValue> {
        let state = self.form_control_state(id)?;
        Some(FormControlEditingValue {
            value: state.value,
            selection_start: state.selection_start,
            selection_end: state.selection_end,
            selection_direction: state.selection_direction,
        })
    }

    fn form_control_validity(&self, _id: Self::NodeId) -> Option<FormControlValidity> {
        None
    }

    /// Whether a check box is neither on nor off.
    fn form_control_indeterminate(&self, _id: Self::NodeId) -> bool {
        false
    }

    fn option_selected_state(&self, _id: Self::NodeId) -> Option<SelectOptionState> {
        None
    }

    fn form_control_form_owner(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
        None
    }

    fn form_control_custom_validity_message(&self, _id: Self::NodeId) -> Option<String> {
        None
    }

    fn top_layer(&self) -> Vec<Self::NodeId> {
        Vec::new()
    }

    /// Whether a custom element says that it is in the state `name`.
    fn has_own_state(&self, _id: Self::NodeId, _name: &str) -> bool {
        false
    }

    /// Whether scripts say something about an element that isn't in its attributes.
    fn has_own_semantics(&self, _id: Self::NodeId) -> bool {
        false
    }

    /// What a custom element says where it has no such attribute.
    fn default_attributes(&self, _id: Self::NodeId) -> Vec<(&str, &str)> {
        Vec::new()
    }

    /// The elements that a script gave for `attribute` instead of their ids.
    fn linked_elements(&self, _id: Self::NodeId, _attribute: &str) -> Option<Vec<Self::NodeId>> {
        None
    }

    /// What the document knows about an element's state beyond its attributes.
    fn element_state(&self, _id: Self::NodeId, _state: ElementState) -> Option<bool> {
        None
    }

    /// The direction of an element, for a document that looks at its text for `dir="auto"`.
    fn element_direction(&self, _id: Self::NodeId) -> Option<TextDirection> {
        None
    }

    fn document(&self) -> Self::NodeId;

    fn is_live(&self, _id: Self::NodeId) -> bool {
        true
    }

    fn is_html_document(&self) -> bool {
        true
    }

    fn quirks_mode(&self) -> QuirksMode {
        QuirksMode::NoQuirks
    }

    fn parent(&self, id: Self::NodeId) -> Option<Self::NodeId>;

    fn prev_sibling(&self, id: Self::NodeId) -> Option<Self::NodeId>;

    fn next_sibling(&self, id: Self::NodeId) -> Option<Self::NodeId>;

    fn dom_children(&self, id: Self::NodeId) -> impl Iterator<Item = Self::NodeId> + '_;

    fn flat_children(&self, id: Self::NodeId) -> impl Iterator<Item = Self::NodeId> + '_ {
        self.dom_children(id)
    }

    fn has_shadow_trees(&self) -> bool {
        false
    }

    fn shadow_init(&self, _id: Self::NodeId) -> Option<ShadowRootInit> {
        None
    }

    fn shadow_root(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
        None
    }

    fn shadow_roots(&self) -> Vec<Self::NodeId> {
        Vec::new()
    }

    fn shadow_host(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
        None
    }

    fn assigned_slot(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
        None
    }

    fn assigned_nodes(&self, _id: Self::NodeId) -> Vec<Self::NodeId> {
        Vec::new()
    }

    fn node_tree_root(&self, id: Self::NodeId) -> Self::NodeId {
        let mut current = id;
        while let Some(parent) = self.parent(current) {
            current = parent;
        }
        current
    }

    fn composed_tree_root(&self, id: Self::NodeId) -> Self::NodeId {
        let mut current = self.node_tree_root(id);
        while let Some(host) = self.shadow_host(current) {
            current = self.node_tree_root(host);
        }
        current
    }

    fn template_contents(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
        None
    }

    fn containing_shadow_root(&self, id: Self::NodeId) -> Option<Self::NodeId> {
        if !self.has_shadow_trees() {
            return None;
        }
        let root = self.node_tree_root(id);
        (self.kind(root) == NodeKind::ShadowRoot).then_some(root)
    }

    fn kind(&self, id: Self::NodeId) -> NodeKind;

    fn opaque_id(&self, id: Self::NodeId) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::Hasher;
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        hasher.finish()
    }

    fn element_name(&self, id: Self::NodeId) -> Option<&QualName>;

    fn processing_instruction_target(&self, _id: Self::NodeId) -> Option<&str> {
        None
    }

    fn attribute(&self, id: Self::NodeId, ns: &Namespace, local: &LocalName) -> Option<&str>;

    fn attributes(&self, id: Self::NodeId) -> impl Iterator<Item = AttributeView<'_>> + '_;

    fn text(&self, id: Self::NodeId) -> Option<&str>;

    fn child_text_content(&self, id: Self::NodeId) -> String {
        self.dom_children(id)
            .filter(|child| self.kind(*child).is_text())
            .filter_map(|child| self.text(child))
            .collect()
    }

    fn doctype_data(&self, _id: Self::NodeId) -> Option<DoctypeView<'_>> {
        None
    }

    fn walk<V>(&self, visitor: &mut V) -> ControlFlow<V::Stop>
    where
        V: NodeVisitor<Self> + ?Sized,
    {
        walk_subtree(self, self.document(), visitor)
    }

    fn has_class(&self, id: Self::NodeId, class: &str) -> bool {
        self.attributes(id).any(|a| {
            a.name.local.as_str() == "class" && a.value.split_whitespace().any(|c| c == class)
        })
    }

    fn first_with_class(&self, id: Self::NodeId, class: &str) -> Option<Self::NodeId> {
        if self.has_class(id, class) {
            return Some(id);
        }
        self.dom_children(id)
            .find_map(|c| self.first_with_class(c, class))
    }

    fn all_with_class(&self, id: Self::NodeId, class: &str) -> Vec<Self::NodeId> {
        let mut out = Vec::new();
        if self.has_class(id, class) {
            out.push(id);
        }
        for child in self.dom_children(id) {
            out.extend(self.all_with_class(child, class));
        }
        out
    }

    fn first_tag(&self, id: Self::NodeId, local: &str) -> Option<Self::NodeId> {
        if self
            .element_name(id)
            .is_some_and(|q| q.local.as_str() == local)
        {
            return Some(id);
        }
        self.dom_children(id).find_map(|c| self.first_tag(c, local))
    }
}

pub trait LayoutDomMut: LayoutDom {
    fn set_form_control_state(&mut self, _id: Self::NodeId, _state: FormControlState) -> bool {
        false
    }

    fn set_form_control_interaction_state(
        &mut self,
        _id: Self::NodeId,
        _state: FormControlInteractionState,
    ) -> bool {
        false
    }

    fn set_option_selected_state(&mut self, _id: Self::NodeId, _state: SelectOptionState) -> bool {
        false
    }

    fn create_element(&mut self, name: QualName) -> Self::NodeId;

    fn create_text(&mut self, data: &str) -> Self::NodeId;

    fn append_child(&mut self, parent: Self::NodeId, child: Self::NodeId);

    fn insert_before(
        &mut self,
        parent: Self::NodeId,
        child: Self::NodeId,
        reference: Option<Self::NodeId>,
    );

    fn move_before(
        &mut self,
        parent: Self::NodeId,
        child: Self::NodeId,
        reference: Option<Self::NodeId>,
    );

    fn remove(&mut self, node: Self::NodeId);

    fn set_attribute(&mut self, node: Self::NodeId, name: QualName, value: &str);

    fn remove_attribute(&mut self, node: Self::NodeId, name: QualName);

    fn set_text(&mut self, node: Self::NodeId, data: &str);

    fn set_inner_html(&mut self, node: Self::NodeId, html: &str);

    fn drain_mutations(&mut self, out: &mut Vec<DomMutation<Self::NodeId>>);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomMutation<Id> {
    Inserted { node: Id, parent: Id },
    Removed { node: Id, former_parent: Id },
    AttributeChanged {
        node: Id,
        name: QualName,
        old_value: Option<String>,
    },
    CharacterDataChanged { node: Id },
    FormControlStateChanged { node: Id },
    SubtreeReplaced { node: Id },
    Moved {
        node: Id,
        from_parent: Id,
        to_parent: Id,
    },
    FormControlInteractionStateChanged { node: Id },
    OptionStateChanged { node: Id },
    FormControlCustomValidityChanged { node: Id },
}

#[cfg(feature = "capture")]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CapturedQualName {
    pub prefix: Option<String>,
    pub ns: String,
    pub local: String,
}

#[cfg(feature = "capture")]
impl From<&QualName> for CapturedQualName {
    fn from(value: &QualName) -> Self {
        Self {
            prefix: value.prefix.as_ref().map(ToString::to_string),
            ns: value.ns.to_string(),
            local: value.local.to_string(),
        }
    }
}

#[cfg(feature = "capture")]
impl CapturedQualName {
    pub fn into_qual_name(self) -> QualName {
        QualName::new(
            self.prefix.map(Prefix::from),
            Namespace::from(self.ns),
            LocalName::from(self.local),
        )
    }
}

#[cfg(feature = "capture")]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CapturedMutation {
    Inserted {
        node: u64,
        parent: u64,
    },
    Removed {
        node: u64,
        former_parent: u64,
    },
    AttributeChanged {
        node: u64,
        name: CapturedQualName,
        old_value: Option<String>,
    },
    CharacterDataChanged {
        node: u64,
    },
    SubtreeReplaced {
        node: u64,
    },
    Moved {
        node: u64,
        from_parent: u64,
        to_parent: u64,
    },
    FormControlStateChanged {
        node: u64,
    },
    FormControlInteractionStateChanged {
        node: u64,
    },
    OptionStateChanged {
        node: u64,
    },
    FormControlCustomValidityChanged {
        node: u64,
    },
}

#[cfg(feature = "capture")]
impl CapturedMutation {
    pub fn capture<Id>(mutation: &DomMutation<Id>, to_raw: impl Fn(&Id) -> u64) -> Self {
        match mutation {
            DomMutation::Inserted { node, parent } => Self::Inserted {
                node: to_raw(node),
                parent: to_raw(parent),
            },
            DomMutation::Removed {
                node,
                former_parent,
            } => Self::Removed {
                node: to_raw(node),
                former_parent: to_raw(former_parent),
            },
            DomMutation::AttributeChanged {
                node,
                name,
                old_value,
            } => Self::AttributeChanged {
                node: to_raw(node),
                name: CapturedQualName::from(name),
                old_value: old_value.clone(),
            },
            DomMutation::CharacterDataChanged { node } => {
                Self::CharacterDataChanged { node: to_raw(node) }
            },
            DomMutation::FormControlStateChanged { node } => {
                Self::FormControlStateChanged { node: to_raw(node) }
            },
            DomMutation::FormControlInteractionStateChanged { node } => {
                Self::FormControlInteractionStateChanged { node: to_raw(node) }
            },
            DomMutation::OptionStateChanged { node } => {
                Self::OptionStateChanged { node: to_raw(node) }
            },
            DomMutation::FormControlCustomValidityChanged { node } => {
                Self::FormControlCustomValidityChanged { node: to_raw(node) }
            },
            DomMutation::SubtreeReplaced { node } => Self::SubtreeReplaced { node: to_raw(node) },
            DomMutation::Moved {
                node,
                from_parent,
                to_parent,
            } => Self::Moved {
                node: to_raw(node),
                from_parent: to_raw(from_parent),
                to_parent: to_raw(to_parent),
            },
        }
    }

    pub fn replay<Id>(self, from_raw: impl Fn(u64) -> Id) -> DomMutation<Id> {
        match self {
            Self::Inserted { node, parent } => DomMutation::Inserted {
                node: from_raw(node),
                parent: from_raw(parent),
            },
            Self::Removed {
                node,
                former_parent,
            } => DomMutation::Removed {
                node: from_raw(node),
                former_parent: from_raw(former_parent),
            },
            Self::AttributeChanged {
                node,
                name,
                old_value,
            } => DomMutation::AttributeChanged {
                node: from_raw(node),
                name: name.into_qual_name(),
                old_value,
            },
            Self::CharacterDataChanged { node } => DomMutation::CharacterDataChanged {
                node: from_raw(node),
            },
            Self::FormControlStateChanged { node } => DomMutation::FormControlStateChanged {
                node: from_raw(node),
            },
            Self::FormControlInteractionStateChanged { node } => {
                DomMutation::FormControlInteractionStateChanged {
                    node: from_raw(node),
                }
            },
            Self::OptionStateChanged { node } => DomMutation::OptionStateChanged {
                node: from_raw(node),
            },
            Self::FormControlCustomValidityChanged { node } => {
                DomMutation::FormControlCustomValidityChanged {
                    node: from_raw(node),
                }
            },
            Self::SubtreeReplaced { node } => DomMutation::SubtreeReplaced {
                node: from_raw(node),
            },
            Self::Moved {
                node,
                from_parent,
                to_parent,
            } => DomMutation::Moved {
                node: from_raw(node),
                from_parent: from_raw(from_parent),
                to_parent: from_raw(to_parent),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NodeKind {
    Document,
    Doctype,
    Element,
    Attribute,
    Text,
    CdataSection,
    Comment,
    ProcessingInstruction,
    DocumentFragment,
    ShadowRoot,
}

impl NodeKind {
    pub fn is_document_fragment(self) -> bool {
        matches!(self, Self::DocumentFragment | Self::ShadowRoot)
    }

    pub fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::CdataSection)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShadowRootMode {
    Open,
    Closed,
}

impl ShadowRootMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotAssignmentMode {
    Named,
    Manual,
}

impl SlotAssignmentMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "named" => Some(Self::Named),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Named => "named",
            Self::Manual => "manual",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShadowRootInit {
    pub mode: ShadowRootMode,
    pub delegates_focus: bool,
    pub clonable: bool,
    pub serializable: bool,
    pub slot_assignment: SlotAssignmentMode,
}

impl Default for ShadowRootInit {
    fn default() -> Self {
        Self {
            mode: ShadowRootMode::Open,
            delegates_focus: false,
            clonable: false,
            serializable: false,
            slot_assignment: SlotAssignmentMode::Named,
        }
    }
}

const SHADOW_HOST_LOCAL_NAMES: &[&str] = &[
    "article",
    "aside",
    "blockquote",
    "body",
    "div",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "main",
    "nav",
    "p",
    "section",
    "span",
];

pub fn may_host_shadow_tree(local: &str) -> bool {
    SHADOW_HOST_LOCAL_NAMES.contains(&local) || is_custom_element_name(local)
}

const RESERVED_NAMES: [&str; 8] = [
    "annotation-xml",
    "color-profile",
    "font-face",
    "font-face-src",
    "font-face-uri",
    "font-face-format",
    "font-face-name",
    "missing-glyph",
];

pub fn is_custom_element_name(local: &str) -> bool {
    let ends_a_name = |byte: u8| {
        byte.is_ascii_uppercase()
            || matches!(byte, 0 | b'\t' | b'\n' | 0x0C | b'\r' | b' ' | b'/' | b'>')
    };
    local.starts_with(|c: char| c.is_ascii_lowercase())
        && local.contains('-')
        && !local.bytes().any(ends_a_name)
        && !RESERVED_NAMES.contains(&local)
}

#[derive(Clone, Copy, Debug)]
pub struct DoctypeView<'a> {
    pub name: &'a str,
    pub public_id: &'a str,
    pub system_id: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct AttributeView<'a> {
    pub name: &'a QualName,
    pub value: &'a str,
}

pub trait NodeVisitor<D: LayoutDom + ?Sized> {
    type Stop;

    fn enter(&mut self, _dom: &D, _id: D::NodeId) -> ControlFlow<Self::Stop, Descent> {
        ControlFlow::Continue(Descent::Descend)
    }

    fn exit(&mut self, _dom: &D, _id: D::NodeId) -> ControlFlow<Self::Stop> {
        ControlFlow::Continue(())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Descent {
    Descend,
    Skip,
}

pub fn walk_subtree<D, V>(dom: &D, root: D::NodeId, visitor: &mut V) -> ControlFlow<V::Stop>
where
    D: LayoutDom + ?Sized,
    V: NodeVisitor<D> + ?Sized,
{
    match visitor.enter(dom, root)? {
        Descent::Skip => ControlFlow::Continue(()),
        Descent::Descend => {
            for child in dom.dom_children(root) {
                walk_subtree(dom, child, visitor)?;
            }
            visitor.exit(dom, root)
        },
    }
}

pub fn walk_flat_subtree<D, V>(dom: &D, root: D::NodeId, visitor: &mut V) -> ControlFlow<V::Stop>
where
    D: LayoutDom + ?Sized,
    V: NodeVisitor<D> + ?Sized,
{
    match visitor.enter(dom, root)? {
        Descent::Skip => ControlFlow::Continue(()),
        Descent::Descend => {
            for child in dom.flat_children(root).collect::<Vec<_>>() {
                walk_flat_subtree(dom, child, visitor)?;
            }
            visitor.exit(dom, root)
        },
    }
}
