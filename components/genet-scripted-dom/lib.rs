#![deny(unsafe_code)]

use std::collections::BTreeMap;

use engine_observables_api::{DomArenaStats, DomNodeKindStats};
use genet_static_dom::{StaticDocument, StaticNodeId};
use layout_dom_api::{
    AttributeView, DoctypeView, DomMutation, ElementState, FormControlEditingValue,
    FormControlInteractionState, FormControlState, FormControlValidity, LayoutDom, LayoutDomMut,
    LocalName, Namespace, NodeKind, QualName, QuirksMode, SelectOptionState, SelectionDirection,
    TextDirection,
};

mod adoption;
mod attributes;
mod autofocus;
mod character_data;
pub mod fragment_strings;
pub use {adoption::SubtreeTransferError, character_data::CharacterData};
use fragment_strings::{
    fragment_key, key_projection, map_name, name_projection, scalar_key, scalar_name_key,
};
mod custom_elements;
mod details;
mod element_index;
mod element_states;
pub use custom_elements::{CustomElementState, ReactionCandidate};
mod event_handler_attributes;
pub use event_handler_attributes::HandlerAttributeChange;
mod held_paths;
pub use held_paths::HeldPath;

mod forms;
mod forms_validation;
mod internals;
pub use forms::{FormControlValueError, activation};
pub use forms_validation::{ValidationMessageCatalog, ValidationMessageKind};
pub use internals::OwnValue;
mod forms_editing;
pub use forms_editing::{
    FormEditCommand, FormEditOutcome, form_edit_byte_offset_from_utf16,
    form_edit_utf16_offset_from_byte,
};
pub mod document_format;
pub mod form_encoding;
pub mod html_authoring;
pub mod source_reconcile;
pub mod html_encoding;
pub mod html_source;
mod meta_scan;
pub use meta_scan::meta_keywords;
mod forms_submission;
pub use forms_submission::{
    FormEntry, FormEntryError, FormEntryValue, FormFile, FormFileBindingIdentity,
    FormFileBindingIdentityError, FormFileId, FormImplicitSubmission,
};
mod forms_directionality;
pub use forms_directionality::{FormDirection, text_directionality};
mod forms_directionality_data;
pub mod parser;
mod registries;
pub use registries::ElementRegistry;
mod serialize;
pub use serialize::MarkupOptions;
mod shadow;
mod style_owners;
mod top_layer;
pub use shadow::{
    AttachShadowError, ShadowRootInit, ShadowRootMode, SlotAssignmentMode, may_host_shadow_tree,
};
pub use style_owners::ChangedSheet;
pub use top_layer::LayerKind;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct NodeId(u64);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeIdentityError {
    ArenaExhausted,
    NodeExhausted,
    InvalidRawId,
    InvalidLocalIndex,
    UnallocatedIdentity,
    CaptureRequiresTranslation,
    UnknownOriginArena,
}

impl std::fmt::Display for NodeIdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ArenaExhausted => "scripted-dom arena identity space exhausted",
            Self::NodeExhausted => "scripted-dom node identity space exhausted",
            Self::InvalidRawId => "node identity has no allocation arena",
            Self::InvalidLocalIndex => "captured node index exceeds the identity field",
            Self::UnallocatedIdentity => "node identity was never allocated by this arena",
            Self::CaptureRequiresTranslation => {
                "foreign-origin node requires explicit capture translation"
            },
            Self::UnknownOriginArena => {
                "captured node names an arena this document never imported from"
            },
        })
    }
}
impl std::error::Error for NodeIdentityError {}

#[derive(Clone, Copy, Debug)]
pub struct ParsedFragment {
    pub root: NodeId,
    pub open_script: Option<NodeId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct CapturedNodeId {
    pub arena: u32,
    pub serial: u64,
}

impl CapturedNodeId {
    fn of(id: NodeId) -> Self {
        Self {
            arena: id.origin_arena_id(),
            serial: id.local_index(),
        }
    }
}

impl NodeId {
    pub const LOCAL_BITS: u32 = 40;
    pub const MAX_LOCAL_INDEX: u64 = (1u64 << Self::LOCAL_BITS) - 1;
    pub const MAX_ARENA_ID: u32 = (1u32 << (64 - Self::LOCAL_BITS)) - 1;

    pub fn raw(self) -> u64 {
        self.0
    }

    pub fn origin_arena_id(self) -> u32 {
        (self.0 >> Self::LOCAL_BITS) as u32
    }

    pub fn local_index(self) -> u64 {
        self.0 & Self::MAX_LOCAL_INDEX
    }

    pub fn try_from_raw(raw: u64) -> Result<Self, NodeIdentityError> {
        let id = Self(raw);
        if id.origin_arena_id() == 0 {
            Err(NodeIdentityError::InvalidRawId)
        } else {
            Ok(id)
        }
    }

    pub fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

fn next_arena_id(counter: &std::sync::atomic::AtomicU32) -> Result<u32, NodeIdentityError> {
    use std::sync::atomic::Ordering;
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            (next != 0 && next <= NodeId::MAX_ARENA_ID).then(|| next + 1)
        })
        .map_err(|_| NodeIdentityError::ArenaExhausted)
}

static NEXT_ARENA_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

#[derive(Default)]
struct FnvHasher(u64);

impl std::hash::Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }
}

type NodeStore = std::collections::HashMap<u64, Node, std::hash::BuildHasherDefault<FnvHasher>>;

struct Node {
    document_encoding: Option<html_encoding::DocumentEncoding>,
    kind: NodeKind,
    name: Option<QualName>,
    scalar_name: Option<Box<QualName>>,
    attrs: Vec<StoredAttribute>,
    text: Option<CharacterData>,
    parent: Option<NodeId>,
    attribute_owner: Option<NodeId>,
    children: Vec<NodeId>,
    form_control: Option<FormControlState>,
    indeterminate: bool,
    form_interaction: Option<FormControlInteractionState>,
    selected_files: Vec<FormFile>,
    option_state: Option<SelectOptionState>,
    custom_validity_message: Option<String>,
    custom_state: CustomElementState,
    is_value: Option<Box<str>>,
    registry: ElementRegistry,
    internals: Option<Box<internals::Internals>>,
}

impl Node {
    fn set_name_key(&mut self, key: QualName) {
        self.scalar_name = name_projection(&key);
        self.name = Some(key);
    }

    fn new(kind: NodeKind) -> Self {
        Self {
            document_encoding: (kind == NodeKind::Document)
                .then(html_encoding::DocumentEncoding::default),
            kind,
            name: None,
            scalar_name: None,
            attrs: Vec::new(),
            text: None,
            parent: None,
            attribute_owner: None,
            children: Vec::new(),
            form_control: None,
            form_interaction: None,
            indeterminate: false,
            selected_files: Vec::new(),
            option_state: None,
            custom_validity_message: None,
            custom_state: CustomElementState::Uncustomized,
            is_value: None,
            registry: ElementRegistry::Global,
            internals: None,
        }
    }
}

struct StoredAttribute {
    name: QualName,
    value: String,
    projection: Option<Box<(QualName, String)>>,
    node: Option<NodeId>,
}

impl StoredAttribute {
    fn new(name: QualName, value: String) -> Self {
        Self::from_keys(scalar_name_key(&name), scalar_key(&value).into_owned())
    }

    fn from_keys(name: QualName, value: String) -> Self {
        let projected_name = name_projection(&name);
        let projected_value = key_projection(&value);
        let projection =
            if projected_name.is_some() || matches!(projected_value, std::borrow::Cow::Owned(_)) {
                Some(Box::new((
                    projected_name.map_or_else(|| name.clone(), |n| *n),
                    projected_value.into_owned(),
                )))
            } else {
                None
            };
        Self {
            name,
            value,
            node: None,
            projection,
        }
    }

    fn scalar_name(&self) -> &QualName {
        self.projection.as_ref().map_or(&self.name, |p| &p.0)
    }

    fn scalar_value(&self) -> &str {
        self.projection.as_ref().map_or(&self.value, |p| &p.1)
    }
}

pub struct ScriptedDom {
    html_decode_options: html_encoding::HtmlDecodeOptions,
    nodes: NodeStore,
    imported_arenas: std::collections::BTreeSet<u32>,
    next_id: u64,
    root: NodeId,
    image_births: Vec<NodeId>,
    details_changes: Vec<(NodeId, bool)>,
    own_controls: internals::OwnControls,
    element_index: element_index::ElementIndex,
    style_owners: style_owners::StyleOwners,
    autofocus: autofocus::Candidates,
    top_layer: top_layer::TopLayer,
    mutations: Vec<DomMutation<NodeId>>,
    reconcile_observation: Option<source_reconcile::ReconcileObservation>,
    mutation_base: u64,
    page_changes: u64,
    observed: Vec<ObservedMutation>,
    observing: bool,
    parsing: bool,
    parser_open: Vec<NodeId>,
    parser_anchor: Option<NodeId>,
    parser_form: Option<NodeId>,
    observed_group: Option<usize>,
    structure_epoch: u64,
    class_epoch: u64,
    shadow_roots: std::collections::HashMap<u64, shadow::ShadowRootData>,
    shadow_hosts: std::collections::HashMap<u64, NodeId>,
    checked_radios: std::collections::HashSet<NodeId>,
    radio_scan_visits: std::cell::Cell<u64>,
    assigned_slots: std::collections::HashMap<u64, NodeId>,
    slot_assignments: std::collections::HashMap<u64, Vec<NodeId>>,
    slot_changes: Vec<NodeId>,
    template_contents: std::collections::HashMap<u64, NodeId>,
    template_content_owners: std::collections::HashMap<u64, NodeId>,
    template_document: Option<NodeId>,
    document_modes: std::collections::HashMap<u64, QuirksMode>,
    document_formats: std::collections::HashMap<u64, document_format::DocumentFormat>,
    reaction_recording: bool,
    reaction_candidates: Vec<ReactionCandidate>,
    registries: registries::Registries,
    handler_attribute_changes: Vec<HandlerAttributeChange>,
    held_paths: Vec<(u64, HeldPath)>,
    arena_id: u32,
}

impl Default for ScriptedDom {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservedMutation {
    ChildList {
        target: NodeId,
        added: Vec<NodeId>,
        removed: Vec<NodeId>,
        previous_sibling: Option<NodeId>,
        next_sibling: Option<NodeId>,
        ancestors: Vec<NodeId>,
    },
    Attributes {
        target: NodeId,
        name: QualName,
        old_value: Option<String>,
        ancestors: Vec<NodeId>,
    },
    CharacterData {
        target: NodeId,
        old_value: Option<CharacterData>,
        ancestors: Vec<NodeId>,
    },
}

#[derive(Debug, Default, Clone)]
pub struct Pins {
    pinned: std::collections::HashSet<NodeId>,
}

impl Pins {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pin(&mut self, id: NodeId) {
        self.pinned.insert(id);
    }

    pub fn unpin(&mut self, id: NodeId) -> bool {
        self.pinned.remove(&id)
    }

    pub fn retire_dead(&mut self, dead: impl IntoIterator<Item = NodeId>) -> usize {
        dead.into_iter().filter(|id| self.pinned.remove(id)).count()
    }

    pub fn is_pinned(&self, id: NodeId) -> bool {
        self.pinned.contains(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.pinned.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.pinned.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty()
    }

    pub fn clear(&mut self) {
        self.pinned.clear();
    }
}

impl ScriptedDom {
    pub fn new() -> Self {
        Self::try_new().expect("scripted-dom arena identity allocation failed")
    }

    pub fn try_new() -> Result<Self, NodeIdentityError> {
        let arena_id = next_arena_id(&NEXT_ARENA_ID)?;
        let mut dom = Self {
            html_decode_options: html_encoding::HtmlDecodeOptions::default(),
            nodes: NodeStore::default(),
            imported_arenas: std::collections::BTreeSet::new(),
            next_id: 0,
            root: NodeId(0),
            image_births: Vec::new(),
            details_changes: Vec::new(),
            own_controls: internals::OwnControls::default(),
            element_index: Default::default(),
            style_owners: style_owners::StyleOwners::default(),
            autofocus: autofocus::Candidates::default(),
            top_layer: top_layer::TopLayer::default(),
            mutations: Vec::new(),
            reconcile_observation: None,
            mutation_base: 0,
            page_changes: 0,
            observed: Vec::new(),
            observing: false,
            parsing: false,
            parser_open: Vec::new(),
            parser_anchor: None,
            parser_form: None,
            observed_group: None,
            structure_epoch: 0,
            class_epoch: 0,
            shadow_roots: std::collections::HashMap::new(),
            shadow_hosts: std::collections::HashMap::new(),
            checked_radios: std::collections::HashSet::new(),
            radio_scan_visits: std::cell::Cell::new(0),
            assigned_slots: std::collections::HashMap::new(),
            slot_assignments: std::collections::HashMap::new(),
            slot_changes: Vec::new(),
            reaction_recording: false,
            reaction_candidates: Vec::new(),
            registries: registries::Registries::default(),
            handler_attribute_changes: Vec::new(),
            held_paths: Vec::new(),
            template_contents: std::collections::HashMap::new(),
            template_content_owners: std::collections::HashMap::new(),
            template_document: None,
            document_modes: std::collections::HashMap::new(),
            document_formats: std::collections::HashMap::new(),
            arena_id,
        };
        dom.root = dom.try_push(Node::new(NodeKind::Document))?;
        Ok(dom)
    }

    pub fn document_encoding(&self, document: NodeId) -> Option<html_encoding::DocumentEncoding> {
        self.nodes.get(&document.raw())?.document_encoding
    }
    pub fn set_document_encoding(
        &mut self,
        document: NodeId,
        encoding: html_encoding::DocumentEncoding,
    ) -> bool {
        let Some(node) = self.nodes.get_mut(&document.raw()) else {
            return false;
        };
        if node.kind != NodeKind::Document {
            return false;
        }
        node.document_encoding = Some(encoding);
        true
    }
    pub fn html_decode_options(&self) -> html_encoding::HtmlDecodeOptions {
        self.html_decode_options
    }
    pub fn set_html_decode_options(&mut self, options: html_encoding::HtmlDecodeOptions) {
        self.html_decode_options = options;
    }

    pub fn arena_id(&self) -> u32 {
        self.arena_id
    }

    fn pack(&self, value: u64) -> NodeId {
        assert!(
            value <= NodeId::MAX_LOCAL_INDEX,
            "scripted-dom node id overflow"
        );
        NodeId((u64::from(self.arena_id) << NodeId::LOCAL_BITS) | value)
    }

    #[inline]
    fn index(&self, id: NodeId) -> u64 {
        self.try_index(id)
            .expect("NodeId is not stored in this document (foreign or retired)")
    }

    #[inline]
    fn try_index(&self, id: NodeId) -> Option<u64> {
        self.nodes.contains_key(&id.raw()).then_some(id.raw())
    }

    pub fn try_capture_node_id(&self, id: NodeId) -> Result<u64, NodeIdentityError> {
        if id.origin_arena_id() != self.arena_id {
            return Err(NodeIdentityError::CaptureRequiresTranslation);
        }
        if id.local_index() >= self.next_id {
            return Err(NodeIdentityError::UnallocatedIdentity);
        }
        Ok(id.local_index())
    }

    pub fn capture_node_id(&self, id: NodeId) -> u64 {
        self.try_capture_node_id(id)
            .expect("node capture identity translation failed")
    }

    pub fn try_remint_node_id(&self, raw: u64) -> Result<NodeId, NodeIdentityError> {
        if raw > NodeId::MAX_LOCAL_INDEX {
            return Err(NodeIdentityError::InvalidLocalIndex);
        }
        if raw >= self.next_id {
            return Err(NodeIdentityError::UnallocatedIdentity);
        }
        Ok(self.pack(raw))
    }

    pub fn remint_node_id(&self, raw: u64) -> NodeId {
        self.try_remint_node_id(raw)
            .expect("captured node identity translation failed")
    }

    pub(crate) fn record_imported_arena(&mut self, arena: u32) {
        self.imported_arenas.insert(arena);
    }

    pub fn imported_arenas(&self) -> impl Iterator<Item = u32> + '_ {
        self.imported_arenas.iter().copied()
    }

    pub fn try_capture_node_identity(
        &self,
        id: NodeId,
    ) -> Result<CapturedNodeId, NodeIdentityError> {
        if id.origin_arena_id() == self.arena_id {
            if id.local_index() >= self.next_id {
                return Err(NodeIdentityError::UnallocatedIdentity);
            }
        } else if !self.imported_arenas.contains(&id.origin_arena_id()) {
            return Err(NodeIdentityError::CaptureRequiresTranslation);
        }
        Ok(CapturedNodeId::of(id))
    }

    pub fn try_remint_node_identity(
        &self,
        captured: CapturedNodeId,
    ) -> Result<NodeId, NodeIdentityError> {
        if captured.arena == self.arena_id {
            return self.try_remint_node_id(captured.serial);
        }
        if !self.imported_arenas.contains(&captured.arena) {
            return Err(NodeIdentityError::UnknownOriginArena);
        }
        if captured.serial > NodeId::MAX_LOCAL_INDEX {
            return Err(NodeIdentityError::InvalidLocalIndex);
        }
        let id = NodeId((u64::from(captured.arena) << NodeId::LOCAL_BITS) | captured.serial);
        if !self.nodes.contains_key(&id.raw()) {
            return Err(NodeIdentityError::UnallocatedIdentity);
        }
        Ok(id)
    }

    pub fn try_create_element(&mut self, name: QualName) -> Result<NodeId, NodeIdentityError> {
        self.try_create_element_key(scalar_name_key(&name))
    }

    pub fn create_element_key(&mut self, name: QualName) -> NodeId {
        self.try_create_element_key(name)
            .expect("scripted-dom node identity allocation failed")
    }

    fn try_create_element_key(&mut self, name: QualName) -> Result<NodeId, NodeIdentityError> {
        let mut node = Node::new(NodeKind::Element);
        if name.ns == markup5ever::ns!(html) {
            if matches!(name.local.as_ref(), "input" | "textarea") {
                node.form_control = Some(FormControlState {
                    selection_start: Some(0),
                    selection_end: Some(0),
                    ..FormControlState::default()
                });
            }
            if matches!(name.local.as_ref(), "input" | "textarea" | "select" | "button" | "fieldset" | "output" | "object") {
                node.form_interaction = Some(FormControlInteractionState::default());
            }
            if matches!(name.local.as_ref(), "select" | "button" | "fieldset" | "output" | "object") {
                node.custom_validity_message = Some(String::new());
            }
            if name.local.as_str() == "option" {
                node.option_state = Some(SelectOptionState {
                    selected: false,
                    dirty: false,
                });
            }
        }
        node.set_name_key(name);
        node.settle_custom_state();
        self.try_push(node)
    }

    pub fn has_image_births(&self) -> bool {
        !self.image_births.is_empty()
    }

    pub fn take_image_births(&mut self) -> Vec<NodeId> {
        std::mem::take(&mut self.image_births)
    }

    pub fn try_create_text(&mut self, data: &str) -> Result<NodeId, NodeIdentityError> {
        self.try_create_text_data(data.into())
    }

    fn try_create_text_data(&mut self, data: CharacterData) -> Result<NodeId, NodeIdentityError> {
        let mut node = Node::new(NodeKind::Text);
        node.text = Some(data);
        self.try_push(node)
    }

    pub fn try_create_document(&mut self) -> Result<NodeId, NodeIdentityError> {
        self.try_push(Node::new(NodeKind::Document))
    }

    pub fn try_create_fragment(&mut self) -> Result<NodeId, NodeIdentityError> {
        self.try_push(Node::new(NodeKind::DocumentFragment))
    }

    pub fn pending_mutations(&self) -> (u64, &[DomMutation<NodeId>]) {
        (self.mutation_base, &self.mutations)
    }

    /// How often the page's tree, attributes and text have changed. What a person enters, checks
    /// or selects is the state of a control and not counted.
    pub fn page_changes(&self) -> u64 {
        self.page_changes + changes_to_the_page(&self.mutations)
    }

    pub fn set_observing(&mut self, on: bool) {
        self.observing = on;
        if !on {
            self.observed.clear();
        }
    }

    pub fn set_parsing(&mut self, on: bool) {
        self.parsing = on;
        if !on {
            self.parser_open.clear();
            self.parser_anchor = None;
            self.parser_form = None;
        }
    }

    pub fn set_parser_guard(
        &mut self,
        open: Vec<NodeId>,
        anchor: Option<NodeId>,
        form: Option<NodeId>,
    ) {
        self.parser_open = open;
        self.parser_anchor = anchor;
        self.parser_form = form;
    }

    pub fn parser_holds(&self, id: NodeId) -> bool {
        if self.parser_form == Some(id) {
            return true;
        }
        if self.parser_open.is_empty() || !self.parser_open.contains(&id) {
            return false;
        }
        let mut cursor = self.parser_anchor;
        while let Some(node) = cursor {
            if node == id {
                return true;
            }
            cursor = self
                .try_index(node)
                .and_then(|key| self.nodes.get(&key))
                .and_then(|node| node.parent);
        }
        false
    }

    pub fn is_observing(&self) -> bool {
        self.observing
    }

    pub fn take_observed(&mut self) -> Vec<ObservedMutation> {
        self.observed_group = None;
        std::mem::take(&mut self.observed)
    }

    pub fn set_observer_group(&mut self, on: bool) {
        self.observed_group = if on && self.observing {
            Some(self.observed.len())
        } else {
            None
        };
    }

    fn ancestor_chain(&self, node: NodeId) -> Vec<NodeId> {
        let mut chain = vec![node];
        let mut cursor = node;
        while let Some(parent) = self.node(cursor).parent {
            chain.push(parent);
            cursor = parent;
        }
        chain
    }

    fn record_implicit_removal(
        &mut self,
        target: NodeId,
        node: NodeId,
        previous_sibling: Option<NodeId>,
        next_sibling: Option<NodeId>,
    ) {
        let group = self.observed_group.take();
        self.record_child_list(
            target,
            Vec::new(),
            vec![node],
            previous_sibling,
            next_sibling,
        );
        self.observed_group = group;
    }

    fn record_child_list(
        &mut self,
        target: NodeId,
        added: Vec<NodeId>,
        removed: Vec<NodeId>,
        previous_sibling: Option<NodeId>,
        next_sibling: Option<NodeId>,
    ) {
        if !self.observing || (added.is_empty() && removed.is_empty()) {
            return;
        }
        if let Some(start) = self.observed_group {
            let merged = self.observed[start..]
                .iter_mut()
                .find_map(|record| match record {
                    ObservedMutation::ChildList {
                        target: existing,
                        added: into_added,
                        removed: into_removed,
                        next_sibling: into_next,
                        ..
                    } if *existing == target => Some((into_added, into_removed, into_next)),
                    _ => None,
                });
            if let Some((into_added, into_removed, into_next)) = merged {
                into_added.extend(added);
                into_removed.extend(removed);
                *into_next = next_sibling;
                return;
            }
        }
        let ancestors = self.ancestor_chain(target);
        self.observed.push(ObservedMutation::ChildList {
            target,
            added,
            removed,
            previous_sibling,
            next_sibling,
            ancestors,
        });
    }

    fn record_attribute(&mut self, target: NodeId, name: QualName, old_value: Option<String>) {
        if !self.observing {
            return;
        }
        let ancestors = self.ancestor_chain(target);
        self.observed.push(ObservedMutation::Attributes {
            target,
            name,
            old_value,
            ancestors,
        });
    }

    fn record_character_data(&mut self, target: NodeId, old_value: Option<CharacterData>) {
        if !self.observing {
            return;
        }
        let ancestors = self.ancestor_chain(target);
        self.observed.push(ObservedMutation::CharacterData {
            target,
            old_value,
            ancestors,
        });
    }

    fn release_subtree(&mut self, node: NodeId) {
        if !self.observing && !self.parsing && !self.reaction_recording {
            self.drop_subtree(node);
        }
    }

    pub fn remove_child(&mut self, child: NodeId) {
        let former_parent = self.node(child).parent;
        let seeds: Vec<_> = former_parent.into_iter().chain([child]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        let previous = self.sibling(child, -1);
        let next = self.sibling(child, 1);
        let was_connected = self.reaction_recording && self.is_connected(child);
        self.detach(child);
        if former_parent.is_some() {
            self.nodes_departed();
        }
        if was_connected {
            self.record_disconnected(child);
        }
        if let Some(former_parent) = former_parent {
            self.record_source_sensitive_mutation(DomMutation::Removed {
                node: child,
                former_parent,
            });
            self.record_child_list(former_parent, Vec::new(), vec![child], previous, next);
            self.reassign_for_parent(former_parent, child);
            self.form_control_children_changed(former_parent);
        }
        self.reconcile_radio_associations(&radio_before, &seeds);
    }

    pub fn attribute_key(&self, id: NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
        self.node(id)
            .attrs
            .iter()
            .find(|a| &a.name.ns == ns && &a.name.local == local)
            .map(|a| a.value.as_str())
    }

    pub fn attribute_keys(&self, id: NodeId) -> impl Iterator<Item = AttributeView<'_>> {
        self.node(id).attrs.iter().map(|a| AttributeView {
            name: &a.name,
            value: &a.value,
        })
    }

    pub fn character_data(&self, node: NodeId) -> Option<&CharacterData> {
        self.node(node).text.as_ref()
    }

    fn append_parser_text(&mut self, node: NodeId, text: &str) {
        let mut value = self.node_mut(node).text.take().unwrap_or_else(|| "".into());
        let old = self.observing.then(|| value.clone());
        value.push_str(text);
        self.node_mut(node).text = Some(value);
        self.record_source_sensitive_mutation(DomMutation::CharacterDataChanged { node });
        self.record_character_data(node, old);
        self.form_control_children_changed(node);
    }

    pub fn set_text_content(&mut self, node: NodeId, data: &str) {
        self.set_dom_text_content(node, data.into());
    }

    pub fn set_dom_text_content(&mut self, node: NodeId, data: CharacterData) {
        let kind = self.node(node).kind;
        if kind == NodeKind::Attribute {
            self.set_attribute_node_key(node, &data.key());
            return;
        }
        if matches!(
            kind,
            NodeKind::Text
                | NodeKind::Comment
                | NodeKind::CdataSection
                | NodeKind::ProcessingInstruction
        ) {
            let old = self.node_mut(node).text.replace(data);
            self.record_source_sensitive_mutation(DomMutation::CharacterDataChanged { node });
            self.record_character_data(node, old);
            self.form_control_children_changed(node);
            return;
        }

        if matches!(kind, NodeKind::Document | NodeKind::Doctype) {
            return;
        }
        if self.node(node).children.is_empty() && data.scalar_text().is_empty() {
            return;
        }

        let radio_before = self.snapshot_radio_associations(&[node]);
        let was_connected = self.reaction_recording && self.is_connected(node);
        let existing = std::mem::take(&mut self.node_mut(node).children);
        let removed = existing.clone();
        for child in existing {
            self.cut_held_paths(child);
            self.node_mut(child).parent = None;
            self.own_controls_moved(child);
            self.structure_epoch += 1;
            if was_connected {
                self.record_disconnected(child);
            }
        }
        self.nodes_departed();
        self.node_mut(node).text = None;
        let mut added = Vec::new();
        if !data.scalar_text().is_empty() {
            let text = self.create_text_data(data);
            self.attach_silent(node, text);
            added.push(text);
        }
        self.record_source_sensitive_mutation(DomMutation::SubtreeReplaced { node });
        if !removed.is_empty() && !added.is_empty() {
            self.note_refilled_style_owner(node);
        }
        self.record_child_list(node, added, removed.clone(), None, None);
        self.reassign_for(node);
        self.form_control_children_changed(node);
        let seeds: Vec<_> = std::iter::once(node)
            .chain(removed.iter().copied())
            .collect();
        self.reconcile_radio_associations(&radio_before, &seeds);
    }

    pub fn create_document(&mut self) -> NodeId {
        self.push(Node::new(NodeKind::Document))
    }

    pub fn quirks_mode_of(&self, document: NodeId) -> QuirksMode {
        self.try_index(document)
            .and_then(|key| self.document_modes.get(&key).copied())
            .unwrap_or(QuirksMode::NoQuirks)
    }

    pub fn set_quirks_mode(&mut self, document: NodeId, mode: QuirksMode) {
        let Some(key) = self.try_index(document) else {
            return;
        };
        if mode == QuirksMode::NoQuirks {
            self.document_modes.remove(&key);
        } else {
            self.document_modes.insert(key, mode);
        }
    }

    pub fn document_format(&self, document: NodeId) -> document_format::DocumentFormat {
        self.try_index(document)
            .and_then(|key| self.document_formats.get(&key).cloned())
            .unwrap_or_default()
    }

    pub fn set_document_format(
        &mut self,
        document: NodeId,
        format: document_format::DocumentFormat,
    ) {
        if let Some(key) = self.try_index(document) {
            self.document_formats.insert(key, format);
        }
    }

    pub fn create_text_data(&mut self, data: CharacterData) -> NodeId {
        self.try_create_text_data(data)
            .expect("scripted-dom node identity allocation failed")
    }

    pub fn create_comment(&mut self, data: &str) -> NodeId {
        self.create_comment_data(data.into())
    }

    pub fn create_comment_data(&mut self, data: CharacterData) -> NodeId {
        let mut node = Node::new(NodeKind::Comment);
        node.text = Some(data);
        self.push(node)
    }

    pub fn create_processing_instruction(&mut self, target: &str, data: &str) -> NodeId {
        self.create_processing_instruction_data(target, data.into())
    }

    pub fn create_processing_instruction_data(
        &mut self,
        target: &str,
        data: CharacterData,
    ) -> NodeId {
        let mut node = Node::new(NodeKind::ProcessingInstruction);
        node.set_name_key(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from(scalar_key(target).as_ref()),
        ));
        node.text = Some(data);
        self.push(node)
    }

    pub fn create_fragment(&mut self) -> NodeId {
        self.push(Node::new(NodeKind::DocumentFragment))
    }

    pub fn create_cdata_section(&mut self, data: &str) -> NodeId {
        self.create_cdata_section_data(data.into())
    }

    pub fn create_cdata_section_data(&mut self, data: CharacterData) -> NodeId {
        let mut node = Node::new(NodeKind::CdataSection);
        node.text = Some(data);
        self.push(node)
    }

    pub fn create_doctype(&mut self, name: &str, public_id: &str, system_id: &str) -> NodeId {
        let mut node = Node::new(NodeKind::Doctype);
        node.text = Some(name.into());
        node.attrs.push(StoredAttribute::new(
            QualName::new(
                None,
                Namespace::from(""),
                LocalName::from(DOCTYPE_PUBLIC_ID),
            ),
            public_id.to_owned(),
        ));
        node.attrs.push(StoredAttribute::new(
            QualName::new(
                None,
                Namespace::from(""),
                LocalName::from(DOCTYPE_SYSTEM_ID),
            ),
            system_id.to_owned(),
        ));
        self.push(node)
    }

    pub fn attribute_qual_name(&self, id: NodeId, qname: &str) -> Option<QualName> {
        self.node(id)
            .attrs
            .iter()
            .map(StoredAttribute::scalar_name)
            .find(|name| qualified_name(name) == qname)
            .cloned()
    }

    pub fn attribute_qual_name_key(&self, id: NodeId, qname: &str) -> Option<QualName> {
        self.node(id)
            .attrs
            .iter()
            .find(|entry| qualified_name(&entry.name) == qname)
            .map(|entry| entry.name.clone())
    }

    pub fn attribute_names(&self, id: NodeId) -> Vec<(String, String, String)> {
        self.attribute_name_keys(id)
            .into_iter()
            .map(|(ns, prefix, local)| {
                (
                    key_projection(&ns).into_owned(),
                    key_projection(&prefix).into_owned(),
                    key_projection(&local).into_owned(),
                )
            })
            .collect()
    }

    pub fn attribute_name_keys(&self, id: NodeId) -> Vec<(String, String, String)> {
        self.node(id)
            .attrs
            .iter()
            .map(|entry| {
                let name = &entry.name;
                (
                    name.ns.as_str().to_string(),
                    name.prefix
                        .as_ref()
                        .map(|p| p.as_str().to_string())
                        .unwrap_or_default(),
                    name.local.as_str().to_string(),
                )
            })
            .collect()
    }

    pub fn qualified_node_name(&self, id: NodeId) -> Option<&QualName> {
        let node = self.node(id);
        node.scalar_name.as_deref().or(node.name.as_ref())
    }

    pub fn qualified_node_name_key(&self, id: NodeId) -> Option<&QualName> {
        self.node(id).name.as_ref()
    }

    pub fn from_serialized_document(html: &str) -> Self {
        Self::from_document_source(html, document_format::DocumentFormat::default())
    }

    pub fn from_document_source(source: &str, format: document_format::DocumentFormat) -> Self {
        let src = match format.syntax {
            document_format::MarkupSyntax::Html => StaticDocument::parse(source),
            document_format::MarkupSyntax::Xml => return parser::parse_xml_document(source, format),
        };
        let mut dom = Self::new();
        let children: Vec<StaticNodeId> = src.dom_children(src.document()).collect();
        for child in children {
            let copied = dom.copy_fragment_node(&src, child);
            dom.attach_silent(dom.root, copied);
            dom.connect_autofocus(copied);
        }
        let root = dom.root;
        dom.inherit_registries(root, ElementRegistry::Global);
        dom.nodes_arrived(&[root]);
        dom.set_quirks_mode(root, LayoutDom::quirks_mode(&src));
        dom.set_document_format(root, format);
        dom.mutations.clear();
        dom
    }

    pub fn from_decoded_document(
        decoded: &html_encoding::DecodedHtmlDocument,
        options: html_encoding::HtmlDecodeOptions,
    ) -> Self {
        let mut dom = Self::from_document_source(&decoded.source, decoded.format.clone());
        dom.set_document_encoding(dom.root, decoded.encoding);
        dom.set_html_decode_options(options);
        dom
    }

    pub fn import_serialized_subtree(&mut self, html: &str) -> Result<NodeId, String> {
        let fragment = StaticDocument::parse_fragment_source(html);
        let mut candidates = if let Some(body) = Self::fragment_body(&fragment) {
            let body_children: Vec<StaticNodeId> = fragment.dom_children(body).collect();
            if !body_children.is_empty() {
                body_children
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        if candidates.is_empty() {
            candidates = fragment
                .dom_children(fragment.document())
                .filter(|&child| {
                    !fragment
                        .element_name(child)
                        .is_some_and(|q| q.local.as_str() == "html")
                })
                .collect();
        }
        if candidates.len() != 1 {
            return Err(format!(
                "serialized subtree must produce exactly one top-level node, got {}",
                candidates.len()
            ));
        }
        Ok(self.copy_fragment_node(&fragment, candidates[0]))
    }

    pub fn parse_markup_fragment(
        &mut self,
        context: NodeId,
        source: &str,
        quirks_mode: QuirksMode,
        is_html: bool,
        scripting: bool,
    ) -> Option<NodeId> {
        self.parse_fragment_input(context, source, quirks_mode, is_html, scripting, false)
            .map(|parsed| parsed.root)
    }

    fn replace_html(&mut self, node: NodeId, html: &str) {
        let source = format!("<!doctype html><html><body>{html}</body></html>");
        let fragment = StaticDocument::parse_fragment_source(&source);
        let mut added = Vec::new();
        if let Some(body) = Self::fragment_body(&fragment) {
            let body_children: Vec<StaticNodeId> = fragment.dom_children(body).collect();
            for child in body_children {
                let copied = self.copy_fragment_node(&fragment, child);
                added.push(copied);
            }
        }
        self.replace_children_with(node, added);
    }

    pub fn replace_inner_fragment(&mut self, node: NodeId, fragment: NodeId) {
        if self.kind(fragment) != NodeKind::DocumentFragment
            || !matches!(
                self.kind(node),
                NodeKind::Element | NodeKind::DocumentFragment | NodeKind::ShadowRoot
            )
        {
            return;
        }
        let mut ancestor = Some(node);
        while let Some(id) = ancestor {
            if id == fragment {
                return;
            }
            ancestor = self
                .parent(id)
                .or_else(|| self.shadow_host_of(id))
                .or_else(|| self.template_host_of(id));
        }
        let added = std::mem::take(&mut self.node_mut(fragment).children);
        self.replace_children_with(node, added);
    }

    fn replace_children_with(&mut self, node: NodeId, added: Vec<NodeId>) {
        if added.is_empty() && self.node(node).children.is_empty() {
            return;
        }
        let radio_before = self.snapshot_radio_associations(&[node]);
        let was_connected = self.reaction_recording && self.is_connected(node);
        let existing = std::mem::take(&mut self.node_mut(node).children);
        let removed = existing.clone();
        for child in existing {
            self.cut_held_paths(child);
            self.node_mut(child).parent = None;
            self.own_controls_moved(child);
            self.structure_epoch += 1;
            if was_connected {
                self.record_disconnected(child);
            }
        }
        self.nodes_departed();
        for &child in &added {
            self.attach_silent(node, child);
            if was_connected {
                self.record_connected(child);
            }
            self.connect_autofocus(child);
        }
        self.record_source_sensitive_mutation(DomMutation::SubtreeReplaced { node });
        if !removed.is_empty() && !added.is_empty() {
            self.note_refilled_style_owner(node);
        }
        self.record_child_list(node, added.clone(), removed.clone(), None, None);
        self.reassign_for(node);
        self.form_control_children_changed(node);
        let seeds: Vec<_> = std::iter::once(node)
            .chain(removed.iter().copied())
            .chain(added.iter().copied())
            .collect();
        self.reconcile_radio_associations(&radio_before, &seeds);
        self.nodes_arrived(&added);
    }

    pub fn parse_dom_fragment(
        &mut self,
        context: NodeId,
        units: &[u16],
        quirks_mode: QuirksMode,
        is_html: bool,
        scripting: bool,
    ) -> Option<ParsedFragment> {
        if !is_html {
            return self.parse_fragment_input(
                context,
                &String::from_utf16(units).ok()?,
                quirks_mode,
                false,
                scripting,
                false,
            );
        }
        self.parse_fragment_input(
            context,
            &fragment_strings::fragment_source(units),
            quirks_mode,
            true,
            scripting,
            true,
        )
    }

    fn parse_fragment_input(
        &mut self,
        context: NodeId,
        source: &str,
        quirks_mode: QuirksMode,
        is_html: bool,
        scripting: bool,
        encoded: bool,
    ) -> Option<ParsedFragment> {
        let context_node = self.node(context);
        let name = context_node
            .name
            .as_ref()
            .filter(|_| context_node.kind == NodeKind::Element);
        let mut ancestors = std::iter::successors(name.map(|_| context), |id| self.parent(*id));
        let parsed = if is_html {
            let has_ancestor_form = ancestors.any(|id| {
                self.element_name(id).is_some_and(|name| {
                    name.ns == markup5ever::ns!(html) && name.local.as_str() == "form"
                })
            });
            let attributes = name.map_or_else(Vec::new, |_| {
                self.attributes(context)
                    .map(|attribute| markup5ever::Attribute {
                        name: attribute.name.clone(),
                        value: attribute.value.into(),
                    })
                    .collect()
            });
            let name = name.cloned().unwrap_or_else(|| {
                QualName::new(None, markup5ever::ns!(html), LocalName::from("body"))
            });
            StaticDocument::parse_html_fragment(
                source,
                name,
                attributes,
                quirks_mode,
                has_ancestor_form,
                scripting,
            )
        } else {
            let html_namespace = markup5ever::ns!(html);
            let mut namespaces = BTreeMap::new();
            if name.is_none() {
                namespaces.insert(None, html_namespace.as_ref());
            }
            for id in ancestors {
                if let Some(name) = self.element_name(id).filter(|name| !name.ns.is_empty()) {
                    namespaces
                        .entry(name.prefix.as_deref())
                        .or_insert(name.ns.as_ref());
                }
                for attribute in self
                    .attributes(id)
                    .filter(|attribute| attribute.name.ns == markup5ever::ns!(xmlns))
                {
                    let prefix = attribute
                        .name
                        .prefix
                        .as_ref()
                        .map(|_| attribute.name.local.as_ref());
                    namespaces.entry(prefix).or_insert(attribute.value);
                }
            }
            StaticDocument::parse_xml_fragment(source, namespaces).ok()?
        };
        let root = if is_html {
            parsed.document_element()?
        } else {
            parsed.document()
        };
        let mut fragment = ParsedFragment {
            root: self.create_fragment(),
            open_script: None,
        };
        for child in parsed.dom_children(root) {
            let copied =
                self.copy_fragment_node_with(&parsed, child, encoded, &mut fragment.open_script);
            self.attach_silent(fragment.root, copied);
        }
        self.nodes_arrived(&[fragment.root]);
        Some(fragment)
    }

    fn node(&self, id: NodeId) -> &Node {
        self.nodes
            .get(&id.raw())
            .expect("NodeId is not stored in this document (foreign or retired)")
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes
            .get_mut(&id.raw())
            .expect("NodeId is not stored in this document (foreign or retired)")
    }

    fn try_push(&mut self, node: Node) -> Result<NodeId, NodeIdentityError> {
        if self.next_id > NodeId::MAX_LOCAL_INDEX {
            return Err(NodeIdentityError::NodeExhausted);
        }
        let id = self.pack(self.next_id);
        self.next_id += 1;
        let image = node
            .name
            .as_ref()
            .is_some_and(|name| name.ns == markup5ever::ns!(html) && &*name.local == "img");
        let is_open_details = element_index::is_open_details(&node);
        self.element_index.add(id, &node);
        self.style_owners.meet(&node);
        assert!(
            self.nodes.insert(id.raw(), node).is_none(),
            "node identity reuse"
        );
        if image {
            self.image_births.push(id);
        }
        if is_open_details {
            self.details_changes.push((id, true));
        }
        Ok(id)
    }

    fn push(&mut self, node: Node) -> NodeId {
        self.try_push(node)
            .expect("scripted-dom node identity allocation failed")
    }

    fn sibling(&self, id: NodeId, delta: isize) -> Option<NodeId> {
        let parent = self.node(id).parent?;
        let kids = &self.node(parent).children;
        let pos = place_among(kids, id)?;
        let target = pos as isize + delta;
        if target < 0 {
            return None;
        }
        kids.get(target as usize).copied()
    }

    fn detach(&mut self, child: NodeId) {
        if let Some(parent) = self.node(child).parent {
            self.own_controls_moved(child);
            self.cut_held_paths(child);
            let kids = &mut self.node_mut(parent).children;
            if let Some(pos) = place_among(kids, child) {
                kids.remove(pos);
            }
        }
        self.node_mut(child).parent = None;
        self.structure_epoch += 1;
    }

    fn attach_at(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        self.detach(child);
        self.node_mut(child).parent = Some(parent);
        self.structure_epoch += 1;
        let idx = reference.and_then(|r| place_among(&self.node(parent).children, r));
        let kids = &mut self.node_mut(parent).children;
        match idx {
            Some(i) => kids.insert(i, child),
            None => kids.push(child),
        }
    }

    fn drop_subtree(&mut self, node: NodeId) {
        let children = std::mem::take(&mut self.node_mut(node).children);
        for child in children {
            self.drop_subtree(child);
        }
        for attr in self.materialized_attributes(node).collect::<Vec<_>>() {
            self.drop_subtree(attr);
        }
        let i = self.index(node);
        self.checked_radios.remove(&node);
        self.own_controls.forget(node);
        if let Some(stored) = self.nodes.remove(&i) {
            self.element_index.take_out(node, &stored);
        }
    }

    pub fn collect(&mut self, extra_roots: impl IntoIterator<Item = NodeId>) -> usize {
        let mut marked: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut stack: Vec<u64> = Vec::new();
        self.seed_mark(self.root, &mut marked, &mut stack);
        for r in extra_roots {
            self.seed_mark(r, &mut marked, &mut stack);
        }
        let reacting = self.reaction_candidates.iter().map(|c| c.node());
        let toggled = self.details_changes.iter().map(|&(details, _)| details);
        let restyled = self.style_owners.waiting();
        let pending: Vec<NodeId> = reacting.chain(toggled).chain(restyled).collect();
        for r in pending {
            self.seed_mark(r, &mut marked, &mut stack);
        }
        while let Some(v) = stack.pop() {
            let neighbours: Vec<NodeId> = match self.nodes.get(&v) {
                Some(node) => node
                    .parent
                    .into_iter()
                    .chain(node.children.iter().copied())
                    .chain(node.attribute_owner)
                    .chain(node.attrs.iter().filter_map(|entry| entry.node))
                    .chain(self.shadow_hosts.get(&v).copied())
                    .chain(self.shadow_roots.get(&v).map(|data| data.host))
                    .chain(self.template_contents.get(&v).copied())
                    .chain(self.template_content_owners.get(&v).copied())
                    .collect(),
                None => continue,
            };
            for nbr in neighbours {
                self.seed_mark(nbr, &mut marked, &mut stack);
            }
        }

        let before = self.nodes.len();
        let index = &mut self.element_index;
        self.nodes.retain(|k, node| {
            let kept = marked.contains(k);
            if !kept {
                index.take_out(NodeId(*k), node);
            }
            kept
        });
        let pruned = before - self.nodes.len();
        if pruned != 0 {
            self.retain_held_nodes(|id| marked.contains(&id.raw()));
        }
        self.prune_shadow_tables();
        self.prune_template_tables();
        let nodes = &self.nodes;
        self.document_modes.retain(|key, _| nodes.contains_key(key));
        self.document_formats.retain(|key, _| nodes.contains_key(key));
        self.checked_radios
            .retain(|id| nodes.contains_key(&id.raw()));
        self.own_controls.retain(|id| nodes.contains_key(&id.raw()));
        self.registries.forget_dead(|id| nodes.contains_key(&id.raw()));
        pruned
    }

    pub fn structure_epoch(&self) -> u64 {
        self.structure_epoch
    }

    pub fn class_epoch(&self) -> u64 {
        self.class_epoch
    }

    pub fn tree_root(&self, id: NodeId) -> Option<NodeId> {
        let mut cursor = self.try_index(id).filter(|i| self.nodes.contains_key(i))?;
        let mut out = id;
        loop {
            if let Some(parent) = self
                .nodes
                .get(&cursor)
                .and_then(|n| n.parent.or(n.attribute_owner))
            {
                out = parent;
                cursor = self.index(parent);
                continue;
            }
            match self.shadow_roots.get(&cursor) {
                Some(data) => match self.try_index(data.host) {
                    Some(host) if self.nodes.contains_key(&host) => {
                        out = data.host;
                        cursor = host;
                    },
                    _ => break,
                },
                None => break,
            }
        }
        Some(out)
    }

    pub fn live_node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn stats(&self) -> DomArenaStats {
        let mut node_kinds = DomNodeKindStats::default();
        let mut attribute_count = 0usize;
        let mut estimated_bytes = std::mem::size_of::<Self>()
            + self.nodes.capacity() * (std::mem::size_of::<u64>() + std::mem::size_of::<Node>())
            + self.mutations.capacity() * std::mem::size_of::<DomMutation<NodeId>>();

        for node in self.nodes.values() {
            match node.kind {
                NodeKind::Document => node_kinds.documents += 1,
                NodeKind::DocumentFragment => node_kinds.document_fragments += 1,
                NodeKind::Doctype => node_kinds.doctypes += 1,
                NodeKind::Element => node_kinds.elements += 1,
                NodeKind::Attribute => {},
                NodeKind::Text | NodeKind::CdataSection => node_kinds.text += 1,
                NodeKind::Comment => node_kinds.comments += 1,
                NodeKind::ProcessingInstruction => node_kinds.processing_instructions += 1,
                NodeKind::ShadowRoot => node_kinds.document_fragments += 1,
            }

            attribute_count += node.attrs.len();
            estimated_bytes += node.attrs.capacity() * std::mem::size_of::<StoredAttribute>();
            estimated_bytes += node.children.capacity() * std::mem::size_of::<NodeId>();
            estimated_bytes += node.name.as_ref().map_or(0, qual_name_bytes);
            estimated_bytes += node.text.as_ref().map_or(0, CharacterData::heap_bytes);
            if let Some(name) = &node.scalar_name {
                estimated_bytes += std::mem::size_of_val(&**name) + qual_name_bytes(name);
            }
            for entry in &node.attrs {
                estimated_bytes += qual_name_bytes(&entry.name);
                estimated_bytes += entry.value.capacity();
                if let Some(projection) = &entry.projection {
                    estimated_bytes += std::mem::size_of_val(&**projection) + qual_name_bytes(&projection.0) + projection.1.capacity();
                }
            }
        }

        DomArenaStats {
            live_nodes: self.nodes.len(),
            node_kinds,
            attribute_count,
            estimated_bytes,
        }
    }

    fn seed_mark(
        &self,
        id: NodeId,
        marked: &mut std::collections::HashSet<u64>,
        stack: &mut Vec<u64>,
    ) {
        if let Some(v) = self.try_index(id) {
            if marked.insert(v) {
                stack.push(v);
            }
        }
    }

    fn attach_silent(&mut self, parent: NodeId, child: NodeId) {
        self.node_mut(child).parent = Some(parent);
        self.structure_epoch += 1;
        self.node_mut(parent).children.push(child);
    }

    fn copy_fragment_node(&mut self, src: &StaticDocument, sid: StaticNodeId) -> NodeId {
        self.copy_fragment_node_with(src, sid, false, &mut None)
    }

    fn copy_fragment_node_with(
        &mut self,
        src: &StaticDocument,
        sid: StaticNodeId,
        encoded: bool,
        open_script: &mut Option<NodeId>,
    ) -> NodeId {
        let key = |text: &str| {
            if encoded {
                fragment_key(text)
            } else {
                scalar_key(text).into_owned()
            }
        };
        let new = match src.kind(sid) {
            NodeKind::Element => {
                let mut node = Node::new(NodeKind::Element);
                if let Some(name) = src.element_name(sid) { node.set_name_key(map_name(name, &key)); }
                if node.name.as_ref().is_some_and(|q| {
                    q.ns == markup5ever::ns!(html)
                        && matches!(q.local.as_str(), "input" | "textarea")
                }) {
                    node.form_control = Some(FormControlState {
                        selection_start: Some(0),
                        selection_end: Some(0),
                        ..FormControlState::default()
                    });
                }
                if node.name.as_ref().is_some_and(|q| q.ns == markup5ever::ns!(html)
                    && matches!(q.local.as_ref(), "input" | "textarea" | "select" | "button" | "fieldset" | "output" | "object")) {
                    node.form_interaction = Some(FormControlInteractionState::default());
                }
                if node.name.as_ref().is_some_and(|q| q.ns == markup5ever::ns!(html)
                    && matches!(q.local.as_ref(), "select" | "button" | "fieldset" | "output" | "object")) {
                    node.custom_validity_message = Some(String::new());
                }
                if node.name.as_ref().is_some_and(|q| q.ns == markup5ever::ns!(html) && q.local.as_str() == "option") {
                    node.option_state = Some(SelectOptionState { selected: false, dirty: false });
                }
                for attr in src.attributes(sid) {
                    node.attrs.push(StoredAttribute::from_keys(
                        map_name(attr.name, &key),
                        key(attr.value),
                    ));
                }
                node.is_value = node.is_attribute();
                let keeps_null = node.keeps_null_registry();
                node.settle_custom_state();
                if node.option_state.is_some() {
                    node.option_state.as_mut().unwrap().selected = node.attrs.iter().any(|entry| {
                        entry.name.ns == markup5ever::ns!()
                            && entry.name.local.as_str() == "selected"
                    });
                }
                let id = self.push(node);
                if keeps_null {
                    self.set_registry(id, ElementRegistry::KeptNull);
                }
                self.record_handler_attributes_of(id);
                id
            },
            kind @ (NodeKind::Text | NodeKind::Comment | NodeKind::CdataSection) => {
                let mut node = Node::new(kind);
                node.text = src.text(sid).map(|text| CharacterData::from_key(&key(text)));
                self.push(node)
            },
            NodeKind::ProcessingInstruction => {
                let target = src.processing_instruction_target(sid).unwrap_or_default();
                self.create_processing_instruction(target, src.text(sid).unwrap_or(""))
            },
            NodeKind::Doctype => match src.doctype_data(sid) {
                Some(d) => self.create_doctype(d.name, d.public_id, d.system_id),
                None => self.create_doctype("html", "", ""),
            },
            other => self.push(Node::new(other)),
        };
        let children: Vec<StaticNodeId> = src.dom_children(sid).collect();
        for child in children {
            let copied = self.copy_fragment_node_with(src, child, encoded, open_script);
            self.attach_silent(new, copied);
        }
        if let Some(contents) = src.template_contents(sid) {
            let dst_contents = self.ensure_template_contents(new);
            for child in src.dom_children(contents).collect::<Vec<_>>() {
                let copied = self.copy_fragment_node_with(src, child, encoded, open_script);
                self.attach_silent(dst_contents, copied);
            }
            self.nodes_arrived(&[dst_contents]);
        }
        if let Some(root) = src.shadow_root(sid) {
            let init = src.shadow_init(sid).unwrap_or_default();
            let dst_root = self.install_shadow_root(new, init, true);
            for child in src.dom_children(root).collect::<Vec<_>>() {
                let copied = self.copy_fragment_node_with(src, child, encoded, open_script);
                self.attach_silent(dst_root, copied);
            }
            self.nodes_arrived(&[dst_root]);
            self.reassign_slots(dst_root);
        }
        if self.node(new).form_control.is_some() {
            self.reset_form_control(new);
        }
        self.set_select_selectedness(new);
        if src.unclosed_script() == Some(sid) {
            *open_script = Some(new);
        }
        new
    }

    fn fragment_body(doc: &StaticDocument) -> Option<StaticNodeId> {
        let html = doc.document_element()?;
        doc.dom_children(html).find(|&c| {
            doc.element_name(c)
                .is_some_and(|q| q.local.as_str() == "body")
        })
    }
}

const DOCTYPE_PUBLIC_ID: &str = "__publicId";
const DOCTYPE_SYSTEM_ID: &str = "__systemId";

pub fn qualified_name(name: &QualName) -> String {
    match name.prefix.as_ref() {
        Some(p) => format!("{}:{}", p.as_str(), name.local.as_str()),
        None => name.local.as_str().to_string(),
    }
}

fn qual_name_bytes(name: &QualName) -> usize {
    name.ns.as_str().len()
        + name.local.as_str().len()
        + name
            .prefix
            .as_ref()
            .map_or(0, |prefix| prefix.as_str().len())
}

impl LayoutDom for ScriptedDom {
    type NodeId = NodeId;

    fn form_control_state(&self, id: NodeId) -> Option<FormControlState> {
        let mut state = self.node(id).form_control.clone()?;
        if self.element_name(id).is_some_and(|name| {
            name.ns == markup5ever::ns!(html) && name.local.as_str() == "textarea"
        }) {
            state.value = crate::forms::api_value_for_state(&state.value);
        }
        Some(state)
    }

    fn form_control_interaction_state(&self, id: NodeId) -> Option<FormControlInteractionState> {
        self.node(id).form_interaction.clone()
    }

    fn form_control_editing_value(&self, id: NodeId) -> Option<FormControlEditingValue> {
        let state = self.node(id).form_control.as_ref()?;
        let interaction = self.node(id).form_interaction.as_ref();
        if let Some(draft) = interaction.and_then(|state| state.draft_value.as_ref()) {
            return Some(FormControlEditingValue {
                value: draft.clone(),
                selection_start: interaction.and_then(|state| state.draft_selection_start),
                selection_end: interaction.and_then(|state| state.draft_selection_end),
                selection_direction: interaction.map_or(SelectionDirection::None, |state| state.draft_selection_direction),
            });
        }
        let value = if self.element_name(id).is_some_and(|name| {
            name.ns == markup5ever::ns!(html) && name.local.as_str() == "textarea"
        }) {
            forms::api_value_for_state(&state.value)
        } else {
            state.value.clone()
        };
        Some(FormControlEditingValue {
            value,
            selection_start: state.selection_start,
            selection_end: state.selection_end,
            selection_direction: state.selection_direction,
        })
    }

    fn form_control_validity(&self, id: NodeId) -> Option<FormControlValidity> {
        self.compute_form_control_validity(id)
    }

    fn form_control_indeterminate(&self, id: NodeId) -> bool {
        self.input_indeterminate(id)
    }

    fn option_selected_state(&self, id: NodeId) -> Option<SelectOptionState> {
        self.node(id).option_state
    }

    fn form_control_form_owner(&self, id: NodeId) -> Option<NodeId> {
        ScriptedDom::form_control_form_owner(self, id)
    }

    fn form_control_custom_validity_message(&self, id: NodeId) -> Option<String> {
        ScriptedDom::form_control_custom_validity_message(self, id)
    }

    fn top_layer(&self) -> Vec<NodeId> {
        self.layers_of(self.root).map(|(node, _)| node).collect()
    }

    fn has_own_state(&self, id: NodeId, name: &str) -> bool {
        ScriptedDom::has_own_state(self, id, name)
    }

    fn has_own_semantics(&self, id: NodeId) -> bool {
        self.says_more_than_its_attributes(id)
    }

    fn default_attributes(&self, id: NodeId) -> Vec<(&str, &str)> {
        self.own_default_attributes(id)
    }

    fn linked_elements(&self, id: NodeId, attribute: &str) -> Option<Vec<NodeId>> {
        self.linked_instead(id, attribute)
    }

    fn element_state(&self, id: NodeId, state: ElementState) -> Option<bool> {
        self.known_element_state(id, state)
    }

    fn element_direction(&self, id: NodeId) -> Option<TextDirection> {
        Some(self.known_direction(id))
    }

    fn document(&self) -> NodeId {
        self.root
    }

    fn is_html_document(&self) -> bool {
        self.document_formats
            .get(&self.index(self.root))
            .is_none_or(document_format::DocumentFormat::is_html)
    }

    fn quirks_mode(&self) -> QuirksMode {
        self.quirks_mode_of(self.root)
    }

    fn is_live(&self, id: NodeId) -> bool {
        self.try_index(id).is_some()
    }

    fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.node(id).parent
    }

    fn prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.sibling(id, -1)
    }

    fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.sibling(id, 1)
    }

    fn dom_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.node(id).children.iter().copied()
    }

    fn flat_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.flat_children_of(id)
    }

    fn has_shadow_trees(&self) -> bool {
        self.has_shadow_roots()
    }

    fn shadow_root(&self, id: NodeId) -> Option<NodeId> {
        self.shadow_root_of(id)
    }

    fn shadow_host(&self, id: NodeId) -> Option<NodeId> {
        self.shadow_host_of(id)
    }

    fn shadow_roots(&self) -> Vec<NodeId> {
        self.shadow_root_ids()
    }

    fn assigned_slot(&self, id: NodeId) -> Option<NodeId> {
        self.assigned_slot_of(id)
    }

    fn assigned_nodes(&self, id: NodeId) -> Vec<NodeId> {
        self.assigned_nodes_of(id)
    }

    fn containing_shadow_root(&self, id: NodeId) -> Option<NodeId> {
        self.containing_shadow_root_of(id)
    }

    fn template_contents(&self, id: NodeId) -> Option<NodeId> {
        self.template_contents_of(id)
    }

    fn shadow_init(&self, id: NodeId) -> Option<ShadowRootInit> {
        self.shadow_root_of(id)
            .and_then(|root| self.shadow_init(root))
    }

    fn kind(&self, id: NodeId) -> NodeKind {
        self.node(id).kind
    }

    fn opaque_id(&self, id: NodeId) -> u64 {
        let _ = self.index(id);
        id.raw()
    }

    fn element_name(&self, id: NodeId) -> Option<&QualName> {
        let node = self.node(id);
        (node.kind == NodeKind::Element)
            .then_some(node.scalar_name.as_deref().or(node.name.as_ref()))
            .flatten()
    }

    fn processing_instruction_target(&self, id: NodeId) -> Option<&str> {
        let node = self.node(id);
        (node.kind == NodeKind::ProcessingInstruction)
            .then_some(node.name.as_ref())
            .flatten()
            .map(|name| name.local.as_str())
    }

    fn attribute(&self, id: NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
        self.node(id)
            .attrs
            .iter()
            .find(|entry| &entry.scalar_name().ns == ns && &entry.scalar_name().local == local)
            .map(StoredAttribute::scalar_value)
    }

    fn attributes(&self, id: NodeId) -> impl Iterator<Item = AttributeView<'_>> + '_ {
        self.node(id).attrs.iter().map(|entry| AttributeView {
            name: entry.scalar_name(),
            value: entry.scalar_value(),
        })
    }

    fn text(&self, id: NodeId) -> Option<&str> {
        let node = self.node(id);
        (node.kind != NodeKind::Attribute)
            .then_some(node.text.as_ref().map(CharacterData::scalar_text))
            .flatten()
    }

    fn doctype_data(&self, id: NodeId) -> Option<DoctypeView<'_>> {
        let node = self.node(id);
        if node.kind != NodeKind::Doctype {
            return None;
        }
        let field = |want: &str| {
            node.attrs
                .iter()
                .find(|entry| entry.name.local.as_str() == want)
                .map_or("", |entry| entry.scalar_value())
        };
        Some(DoctypeView {
            name: node
                .text
                .as_ref()
                .map(CharacterData::scalar_text)
                .unwrap_or(""),
            public_id: field(DOCTYPE_PUBLIC_ID),
            system_id: field(DOCTYPE_SYSTEM_ID),
        })
    }
}

impl LayoutDomMut for ScriptedDom {
    fn set_form_control_state(&mut self, id: NodeId, mut state: FormControlState) -> bool {
        let Some(name) = self.element_name(id).cloned() else {
            return false;
        };
        if name.ns != markup5ever::ns!(html) || !matches!(name.local.as_str(), "input" | "textarea")
        {
            return false;
        }
        if name.local.as_str() == "input" {
            let kind = self.input_type_for_state(id);
            match crate::forms::value_mode_for_state(&kind) {
                crate::forms::InputValueModeForState::Value => {
                    let min = self.attribute(id, &markup5ever::ns!(), &LocalName::from("min"));
                    let max = self.attribute(id, &markup5ever::ns!(), &LocalName::from("max"));
                    let step = self.attribute(id, &markup5ever::ns!(), &LocalName::from("step"));
                    let multiple = self
                        .attribute(id, &markup5ever::ns!(), &LocalName::from("multiple"))
                        .is_some();
                    let step_base =
                        self.attribute(id, &markup5ever::ns!(), &LocalName::from("value"));
                    state.value = crate::forms::sanitize_value_for_state(
                        &kind,
                        &state.value,
                        min,
                        max,
                        step,
                        multiple,
                        step_base,
                    );
                },
                crate::forms::InputValueModeForState::Default => {
                    state.value = self
                        .attribute(id, &markup5ever::ns!(), &LocalName::from("value"))
                        .unwrap_or("")
                        .to_owned()
                },
                crate::forms::InputValueModeForState::DefaultOn => {
                    state.value = self
                        .attribute(id, &markup5ever::ns!(), &LocalName::from("value"))
                        .unwrap_or("on")
                        .to_owned()
                },
                crate::forms::InputValueModeForState::Filename => state.value.clear(),
            }
            crate::forms::clamp_selection_for_state(&mut state, &kind);
        } else {
            crate::forms::clamp_selection_for_state(&mut state, "textarea");
        }
        if name.local.as_str() == "textarea" {
            let current_raw = self.node(id).form_control.as_ref().unwrap().value.clone();
            if crate::forms::api_value_for_state(&current_raw) == state.value {
                state.value = current_raw;
            }
        }
        let Some(slot) = self.node_mut(id).form_control.as_mut() else {
            return false;
        };
        let changed = *slot != state;
        *slot = state;
        self.sync_checked_radio(id);
        if changed {
            self.mutations
                .push(DomMutation::FormControlStateChanged { node: id });
        }
        true
    }

    fn set_form_control_interaction_state(
        &mut self,
        id: NodeId,
        state: FormControlInteractionState,
    ) -> bool {
        let Some(slot) = self.node_mut(id).form_interaction.as_mut() else {
            return false;
        };
        if *slot != state {
            *slot = state;
            self.mutations.push(DomMutation::FormControlInteractionStateChanged { node: id });
        }
        true
    }

    fn set_option_selected_state(&mut self, id: NodeId, state: SelectOptionState) -> bool {
        if self.element_name(id).map_or(true, |q| q.ns != markup5ever::ns!(html) || q.local.as_str() != "option") {
            return false;
        }
        let Some(slot) = self.node_mut(id).option_state.as_mut() else {
            return false;
        };
        if *slot != state {
            *slot = state;
            self.mutations.push(DomMutation::OptionStateChanged { node: id });
        }
        true
    }

    fn create_element(&mut self, name: QualName) -> NodeId {
        self.try_create_element(name)
            .expect("scripted-dom node identity allocation failed")
    }

    fn create_text(&mut self, data: &str) -> NodeId {
        self.try_create_text(data)
            .expect("scripted-dom node identity allocation failed")
    }

    fn append_child(&mut self, parent: NodeId, child: NodeId) {
        let former_parent = self.node(child).parent;
        let former_select = self.option_select_ancestor(child);
        let destination_select = if self.html_name(parent) == Some("select") {
            Some(parent)
        } else {
            self.option_select_ancestor(parent)
        };
        let seeds: Vec<_> = former_parent.into_iter().chain([parent, child]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        if let Some(former_parent) = former_parent {
            let previous = self.sibling(child, -1);
            let next = self.sibling(child, 1);
            self.record_source_sensitive_mutation(DomMutation::Removed {
                node: child,
                former_parent,
            });
            self.record_implicit_removal(former_parent, child, previous, next);
        }
        let was_connected = self.reaction_recording && self.is_connected(child);
        self.detach(child);
        if former_parent.is_some() {
            self.nodes_departed();
        }
        if was_connected {
            self.record_disconnected(child);
        }
        if let Some(former_parent) = former_parent
            && (former_select.is_none() || former_select != destination_select)
        {
            self.form_control_children_changed(former_parent);
        }
        self.node_mut(child).parent = Some(parent);
        self.structure_epoch += 1;
        self.node_mut(parent).children.push(child);
        if self.reaction_recording && self.is_connected(child) {
            self.record_connected(child);
        }
        self.connect_autofocus(child);
        self.record_source_sensitive_mutation(DomMutation::Inserted {
            node: child,
            parent,
        });
        let previous = self.sibling(child, -1);
        self.record_child_list(parent, vec![child], Vec::new(), previous, None);
        self.form_control_option_subtree_inserted(child, former_select);
        self.form_control_children_changed(parent);
        self.reassign_for_parent(parent, child);
        self.reconcile_radio_associations(&radio_before, &seeds);
        self.nodes_arrived(&[child]);
    }

    fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        let reference = match reference {
            Some(same) if same == child => self.sibling(child, 1),
            other => other,
        };
        let former_parent = self.node(child).parent;
        let former_select = self.option_select_ancestor(child);
        let destination_select = if self.html_name(parent) == Some("select") {
            Some(parent)
        } else {
            self.option_select_ancestor(parent)
        };
        let seeds: Vec<_> = former_parent.into_iter().chain([parent, child]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        if let Some(former_parent) = former_parent {
            let previous = self.sibling(child, -1);
            let next = self.sibling(child, 1);
            self.record_source_sensitive_mutation(DomMutation::Removed {
                node: child,
                former_parent,
            });
            self.record_implicit_removal(former_parent, child, previous, next);
        }
        let was_connected = self.reaction_recording && self.is_connected(child);
        self.detach(child);
        if former_parent.is_some() {
            self.nodes_departed();
        }
        if was_connected {
            self.record_disconnected(child);
        }
        self.attach_at(parent, child, reference);
        if self.reaction_recording && self.is_connected(child) {
            self.record_connected(child);
        }
        self.connect_autofocus(child);
        self.record_source_sensitive_mutation(DomMutation::Inserted {
            node: child,
            parent,
        });
        let previous = self.sibling(child, -1);
        let next = self.sibling(child, 1);
        self.record_child_list(parent, vec![child], Vec::new(), previous, next);
        if let Some(former_parent) = former_parent
            && (former_select.is_none() || former_select != destination_select)
        {
            self.form_control_children_changed(former_parent);
        }
        self.form_control_option_subtree_inserted(child, former_select);
        self.form_control_children_changed(parent);
        self.reassign_for_parent(parent, child);
        self.reconcile_radio_associations(&radio_before, &seeds);
        self.nodes_arrived(&[child]);
    }

    fn move_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        let from_parent = self.node(child).parent;
        let former_select = self.option_select_ancestor(child);
        let destination_select = if self.html_name(parent) == Some("select") {
            Some(parent)
        } else {
            self.option_select_ancestor(parent)
        };
        let reference = if reference == Some(child) {
            self.sibling(child, 1)
        } else {
            reference
        };
        if from_parent == Some(parent) && self.sibling(child, 1) == reference {
            return;
        }
        let seeds: Vec<_> = from_parent.into_iter().chain([parent, child]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        let was_previous = self.sibling(child, -1);
        let was_next = self.sibling(child, 1);
        let was_connected = self.reaction_recording && self.is_connected(child);
        self.attach_at(parent, child, reference);
        if was_connected {
            self.record_moved(child);
        }
        if let Some(from_parent) = from_parent {
            self.record_child_list(from_parent, Vec::new(), vec![child], was_previous, was_next);
        }
        let previous = self.sibling(child, -1);
        let next = self.sibling(child, 1);
        self.record_child_list(parent, vec![child], Vec::new(), previous, next);
        if let Some(from_parent) = from_parent
            && (former_select.is_none() || former_select != destination_select)
        {
            self.form_control_children_changed(from_parent);
        }
        self.form_control_option_subtree_inserted(child, former_select);
        self.form_control_children_changed(parent);
        match from_parent {
            Some(from_parent) => self.record_source_sensitive_mutation(DomMutation::Moved {
                node: child,
                from_parent,
                to_parent: parent,
            }),
            None => self.record_source_sensitive_mutation(DomMutation::Inserted {
                node: child,
                parent,
            }),
        }
        self.own_controls_moved(child);
        if let Some(from_parent) = from_parent {
            self.reassign_for(from_parent);
        }
        self.reassign_for_parent(parent, child);
        self.reconcile_radio_associations(&radio_before, &seeds);
    }

    fn remove(&mut self, node: NodeId) {
        let former_parent = self.node(node).parent;
        let seeds: Vec<_> = former_parent.into_iter().chain([node]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        let previous = self.sibling(node, -1);
        let next = self.sibling(node, 1);
        let was_connected = self.reaction_recording && self.is_connected(node);
        self.detach(node);
        self.nodes_departed();
        if was_connected {
            self.record_disconnected(node);
        }
        if let Some(former_parent) = former_parent {
            self.record_source_sensitive_mutation(DomMutation::Removed {
                node,
                former_parent,
            });
            self.record_child_list(former_parent, Vec::new(), vec![node], previous, next);
            self.reassign_for_parent(former_parent, node);
            self.form_control_children_changed(former_parent);
        }
        self.release_subtree(node);
        self.reconcile_radio_associations(&radio_before, &seeds);
    }

    fn set_attribute(&mut self, node: NodeId, name: QualName, value: &str) {
        self.set_attribute_keys(node, scalar_name_key(&name), &scalar_key(value));
    }

    fn remove_attribute(&mut self, node: NodeId, name: QualName) {
        self.remove_attribute_keys(node, &scalar_name_key(&name));
    }

    fn set_text(&mut self, node: NodeId, data: &str) {
        let old = self.node_mut(node).text.replace(data.into());
        self.record_source_sensitive_mutation(DomMutation::CharacterDataChanged { node });
        self.record_character_data(node, old);
        self.form_control_children_changed(node);
    }

    fn set_inner_html(&mut self, node: NodeId, html: &str) {
        self.replace_html(node, html);
    }

    fn drain_mutations(&mut self, out: &mut Vec<DomMutation<NodeId>>) {
        self.mutation_base = self
            .mutation_base
            .saturating_add(self.mutations.len() as u64);
        self.page_changes += changes_to_the_page(&self.mutations);
        out.append(&mut self.mutations);
    }
}

fn place_among(kids: &[NodeId], child: NodeId) -> Option<usize> {
    let last = kids.len().checked_sub(1)?;
    (0..=last / 2).find_map(|step| {
        if kids[step] == child {
            Some(step)
        } else {
            (kids[last - step] == child).then_some(last - step)
        }
    })
}

fn changes_to_the_page(mutations: &[DomMutation<NodeId>]) -> u64 {
    let of_a_control = |mutation: &&DomMutation<NodeId>| {
        matches!(
            mutation,
            DomMutation::FormControlStateChanged { .. }
                | DomMutation::FormControlInteractionStateChanged { .. }
                | DomMutation::OptionStateChanged { .. }
                | DomMutation::FormControlCustomValidityChanged { .. }
        )
    };
    (mutations.len() - mutations.iter().filter(of_a_control).count()) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_dom_api::CapturedMutation;

    fn qual(local: &str) -> QualName {
        QualName::new(None, Namespace::from(""), LocalName::from(local))
    }

    #[test]
    fn mutate_read_and_record() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();

        let div = dom.create_element(qual("div"));
        dom.append_child(root, div);
        let text = dom.create_text("hello");
        dom.append_child(div, text);
        dom.set_attribute(div, qual("id"), "main");

        assert_eq!(dom.kind(div), NodeKind::Element);
        assert_eq!(dom.element_name(div).unwrap().local, LocalName::from("div"));
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![div]);
        assert_eq!(dom.dom_children(div).collect::<Vec<_>>(), vec![text]);
        assert_eq!(dom.parent(text), Some(div));
        assert_eq!(dom.text(text), Some("hello"));
        assert_eq!(
            dom.attribute(div, &Namespace::from(""), &LocalName::from("id")),
            Some("main")
        );

        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert_eq!(muts.len(), 3);
        let mut again = Vec::new();
        dom.drain_mutations(&mut again);
        assert!(again.is_empty());
    }

    #[test]
    fn each_document_keeps_its_own_mode_until_it_is_collected() {
        let mut dom = ScriptedDom::from_serialized_document("<p>x</p>");
        assert_eq!(dom.quirks_mode(), QuirksMode::Quirks);
        let secondary = dom.create_document();
        assert_eq!(dom.quirks_mode_of(secondary), QuirksMode::NoQuirks);
        dom.set_quirks_mode(secondary, QuirksMode::LimitedQuirks);
        assert_eq!(dom.quirks_mode_of(secondary), QuirksMode::LimitedQuirks);
        assert_eq!(dom.quirks_mode(), QuirksMode::Quirks);
        dom.collect(std::iter::empty());
        assert_eq!(dom.document_modes.len(), 1);
        assert_eq!(
            ScriptedDom::from_serialized_document("<!DOCTYPE html><p>x</p>").quirks_mode(),
            QuirksMode::NoQuirks
        );
    }

    #[test]
    fn pending_mutations_can_be_observed_without_stealing_layouts_batch() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let child = dom.create_element(qual("div"));
        dom.append_child(root, child);

        let (base, pending) = dom.pending_mutations();
        assert_eq!(base, 0);
        assert_eq!(pending.len(), 1);

        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);
        assert_eq!(drained.len(), 1);
        let (next_base, pending) = dom.pending_mutations();
        assert_eq!(next_base, base + 1);
        assert!(pending.is_empty());
    }

    #[test]
    fn observed_record_is_off_until_asked_and_then_spec_shaped() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let host = dom.create_element(qual("div"));
        dom.append_child(root, host);
        assert!(dom.take_observed().is_empty());

        dom.set_observing(true);
        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        dom.append_child(host, a);
        dom.append_child(host, b);
        dom.set_attribute(a, qual("id"), "one");
        dom.set_attribute(a, qual("id"), "two");
        dom.remove_child(a);

        let observed = dom.take_observed();
        assert_eq!(observed.len(), 5);
        assert_eq!(
            observed[0],
            ObservedMutation::ChildList {
                target: host,
                added: vec![a],
                removed: vec![],
                previous_sibling: None,
                next_sibling: None,
                ancestors: vec![host, root],
            }
        );
        match &observed[1] {
            ObservedMutation::ChildList {
                previous_sibling, ..
            } => assert_eq!(*previous_sibling, Some(a)),
            other => panic!("expected childList, got {other:?}"),
        }
        assert_eq!(
            observed[2],
            ObservedMutation::Attributes {
                target: a,
                name: qual("id"),
                old_value: None,
                ancestors: vec![a, host, root],
            }
        );
        match &observed[3] {
            ObservedMutation::Attributes { old_value, .. } => {
                assert_eq!(old_value.as_deref(), Some("one"))
            },
            other => panic!("expected attributes, got {other:?}"),
        }
        assert_eq!(
            observed[4],
            ObservedMutation::ChildList {
                target: host,
                added: vec![],
                removed: vec![a],
                previous_sibling: None,
                next_sibling: Some(b),
                ancestors: vec![host, root],
            }
        );
        assert!(dom.take_observed().is_empty());
        let mut layout = Vec::new();
        dom.drain_mutations(&mut layout);
        assert_eq!(layout.len(), 6);
    }

    #[test]
    fn observed_inner_html_and_text_content_carry_both_sides() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let host = dom.create_element(qual("div"));
        dom.append_child(root, host);
        dom.set_observing(true);
        dom.set_inner_html(host, "<p>x</p>");
        let observed = dom.take_observed();
        let ObservedMutation::ChildList { added, removed, .. } = &observed[0] else {
            panic!("expected childList");
        };
        assert_eq!(added.len(), 1);
        assert!(removed.is_empty());
        let paragraph = added[0];

        dom.set_text_content(host, "plain");
        let observed = dom.take_observed();
        let ObservedMutation::ChildList { added, removed, .. } = &observed[0] else {
            panic!("expected childList");
        };
        assert_eq!(removed, &vec![paragraph]);
        assert_eq!(added.len(), 1);
        assert!(dom.is_live(paragraph));

        let text = added[0];
        dom.set_text(text, "next");
        let observed = dom.take_observed();
        assert_eq!(
            observed[0],
            ObservedMutation::CharacterData {
                target: text,
                old_value: Some("plain".into()),
                ancestors: vec![text, host, root],
            }
        );
    }

    #[test]
    fn character_data_projects_unpaired_units_only_for_layout() {
        let mut dom = ScriptedDom::new();
        let text =
            dom.create_text_data(CharacterData::from_units(vec![0xd800, b'x' as u16, 0xdc00]));
        assert_eq!(dom.text(text), Some("\u{fffd}x\u{fffd}"));
        let mut exact = Vec::new();
        dom.character_data(text)
            .unwrap()
            .append_units_to(&mut exact);
        assert_eq!(exact, [0xd800, 120, 0xdc00]);
        dom.set_dom_text_content(text, CharacterData::from_units(vec![0xd800, 0xdc00]));
        assert_eq!(dom.text(text), Some("\u{10000}"));
    }

    #[test]
    fn document_text_content_setter_preserves_its_children() {
        let mut dom = ScriptedDom::new();
        let document = dom.document();
        let html = dom.create_element(qual("html"));
        let marker = dom.create_comment("kept");
        dom.append_child(document, marker);
        dom.append_child(document, html);

        let mut setup = Vec::new();
        dom.drain_mutations(&mut setup);
        dom.set_observing(true);
        let before_children: Vec<_> = dom.dom_children(document).collect();
        let before_epoch = dom.structure_epoch();
        let (before_base, before_pending) = dom.pending_mutations();
        assert!(before_pending.is_empty());

        dom.set_text_content(document, "a");

        assert_eq!(
            dom.dom_children(document).collect::<Vec<_>>(),
            before_children
        );
        assert_eq!(dom.kind(before_children[0]), NodeKind::Comment);
        assert_eq!(dom.kind(before_children[1]), NodeKind::Element);
        assert_eq!(dom.structure_epoch(), before_epoch);
        let (after_base, after_pending) = dom.pending_mutations();
        assert_eq!(after_base, before_base);
        assert!(after_pending.is_empty());
        assert!(dom.take_observed().is_empty());
    }

    #[test]
    fn set_inner_html_builds_subtree() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let div = dom.create_element(qual("div"));
        dom.append_child(root, div);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.set_inner_html(div, "<p>hi</p><span>x</span>");

        let kids: Vec<_> = dom.dom_children(div).collect();
        assert_eq!(kids.len(), 2);
        assert_eq!(
            dom.element_name(kids[0]).unwrap().local,
            LocalName::from("p")
        );
        assert_eq!(
            dom.element_name(kids[1]).unwrap().local,
            LocalName::from("span")
        );
        let p_kids: Vec<_> = dom.dom_children(kids[0]).collect();
        assert_eq!(p_kids.len(), 1);
        assert_eq!(dom.text(p_kids[0]), Some("hi"));

        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert!(matches!(
            muts.as_slice(),
            [DomMutation::SubtreeReplaced { .. }]
        ));
    }

    #[test]
    fn siblings_and_remove() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        dom.append_child(root, a);
        dom.append_child(root, b);

        assert_eq!(dom.next_sibling(a), Some(b));
        assert_eq!(dom.prev_sibling(b), Some(a));
        assert_eq!(dom.prev_sibling(a), None);

        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.remove(a);
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![b]);
        assert_eq!(dom.next_sibling(b), None);

        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert!(matches!(muts.as_slice(), [DomMutation::Removed { .. }]));
    }

    #[test]
    fn insert_before_orders_and_appends() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let a = dom.create_element(qual("a"));
        let c = dom.create_element(qual("c"));
        dom.append_child(root, a);
        dom.append_child(root, c);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        let b = dom.create_element(qual("b"));
        dom.insert_before(root, b, Some(c));
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![a, b, c]);
        assert_eq!(dom.parent(b), Some(root));

        let d = dom.create_element(qual("d"));
        dom.insert_before(root, d, None);
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![a, b, c, d]);

        let orphan = dom.create_element(qual("orphan"));
        let e = dom.create_element(qual("e"));
        dom.insert_before(root, e, Some(orphan));
        assert_eq!(
            dom.dom_children(root).collect::<Vec<_>>(),
            vec![a, b, c, d, e]
        );

        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert_eq!(muts.len(), 3);
        assert!(
            muts.iter()
                .all(|m| matches!(m, DomMutation::Inserted { parent, .. } if *parent == root))
        );
    }

    #[test]
    fn in_tree_insert_reports_the_removal_too() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        let child = dom.create_element(qual("child"));
        dom.append_child(root, a);
        dom.append_child(root, b);
        dom.append_child(a, child);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.insert_before(b, child, None);
        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert_eq!(
            muts,
            vec![
                DomMutation::Removed {
                    node: child,
                    former_parent: a,
                },
                DomMutation::Inserted {
                    node: child,
                    parent: b,
                },
            ]
        );
    }

    #[test]
    fn move_before_moves_across_parents_with_one_moved_record() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        let child = dom.create_element(qual("child"));
        let b_kid = dom.create_element(qual("bkid"));
        dom.append_child(root, a);
        dom.append_child(root, b);
        dom.append_child(a, child);
        dom.append_child(b, b_kid);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.move_before(b, child, Some(b_kid));
        assert_eq!(dom.parent(child), Some(b));
        assert_eq!(dom.dom_children(b).collect::<Vec<_>>(), vec![child, b_kid]);
        assert!(dom.dom_children(a).next().is_none());

        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert_eq!(
            muts,
            vec![DomMutation::Moved {
                node: child,
                from_parent: a,
                to_parent: b,
            }]
        );
    }

    #[test]
    fn move_before_same_parent_reorders_and_noops_in_place() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        let c = dom.create_element(qual("c"));
        dom.append_child(root, a);
        dom.append_child(root, b);
        dom.append_child(root, c);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.move_before(root, c, Some(a));
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![c, a, b]);
        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert_eq!(
            muts,
            vec![DomMutation::Moved {
                node: c,
                from_parent: root,
                to_parent: root,
            }]
        );

        dom.move_before(root, c, Some(a));
        dom.move_before(root, c, Some(c));
        dom.move_before(root, b, None);
        let mut noop = Vec::new();
        dom.drain_mutations(&mut noop);
        assert_eq!(noop, Vec::new());
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![c, a, b]);
    }

    #[test]
    fn remove_attribute_records_and_noops() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let div = dom.create_element(qual("div"));
        dom.append_child(root, div);
        dom.set_attribute(div, qual("id"), "main");
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.remove_attribute(div, qual("id"));
        assert_eq!(
            dom.attribute(div, &Namespace::from(""), &LocalName::from("id")),
            None
        );
        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        assert!(matches!(
            muts.as_slice(),
            [DomMutation::AttributeChanged { old_value: Some(v), .. }] if v.as_str() == "main"
        ));

        dom.remove_attribute(div, qual("id"));
        let mut again = Vec::new();
        dom.drain_mutations(&mut again);
        assert!(again.is_empty());
    }

    #[test]
    fn drained_mutations_round_trip_through_captured_postcard() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let div = dom.create_element(qual("div"));
        dom.append_child(root, div);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        dom.set_attribute(div, qual("id"), "main");
        dom.remove_attribute(div, qual("id"));

        let mut muts = Vec::new();
        dom.drain_mutations(&mut muts);
        let captured: Vec<_> = muts
            .iter()
            .map(|m| CapturedMutation::capture(m, |id| dom.capture_node_id(*id)))
            .collect();
        let bytes = postcard::to_stdvec(&captured).expect("serialize captured mutations");
        let decoded: Vec<CapturedMutation> =
            postcard::from_bytes(&bytes).expect("decode captured mutations");
        let replayed: Vec<_> = decoded
            .into_iter()
            .map(|m| m.replay(|raw| dom.remint_node_id(raw)))
            .collect();

        assert_eq!(replayed, muts);
    }

    #[test]
    fn stats_count_node_kinds_attributes_and_bytes() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let html = dom.create_element(qual("html"));
        let body = dom.create_element(qual("body"));
        let text = dom.create_text("hello");
        let comment = dom.create_comment("note");
        let frag = dom.create_fragment();
        dom.append_child(root, html);
        dom.append_child(html, body);
        dom.append_child(body, text);
        dom.append_child(body, comment);
        dom.append_child(body, frag);
        dom.set_attribute(body, qual("class"), "main");
        dom.set_attribute(body, qual("data-x"), "1");

        let stats = dom.stats();
        assert_eq!(stats.live_nodes, 6);
        assert_eq!(stats.node_kinds.documents, 1);
        assert_eq!(stats.node_kinds.elements, 2);
        assert_eq!(stats.node_kinds.text, 1);
        assert_eq!(stats.node_kinds.comments, 1);
        assert_eq!(stats.node_kinds.document_fragments, 1);
        assert_eq!(stats.attribute_count, 2);
        assert!(stats.estimated_bytes >= std::mem::size_of::<ScriptedDom>());
    }

    #[test]
    fn secondary_root_is_same_document() {
        let mut dom = ScriptedDom::new();
        let primary = dom.document();
        let secondary = dom.create_document();
        let div = dom.create_element(qual("div"));
        dom.append_child(secondary, div);
        assert_eq!(dom.parent(div), Some(secondary));
        assert_ne!(primary, secondary);
        assert_eq!(dom.kind(primary), NodeKind::Document);
        assert_eq!(dom.kind(secondary), NodeKind::Document);
    }

    #[test]
    #[should_panic(expected = "not stored in this document")]
    fn cross_document_node_id_panics() {
        let mut a = ScriptedDom::new();
        let b = ScriptedDom::new();
        let id_in_a = a.create_element(qual("div"));
        let _ = b.kind(id_in_a);
    }

    #[test]
    fn distinct_documents_get_distinct_tags() {
        let a = ScriptedDom::new();
        let b = ScriptedDom::new();
        assert_ne!(a.document().raw(), b.document().raw());
    }

    #[test]
    fn captured_node_id_remints_for_another_document() {
        let a = ScriptedDom::new();
        let b = ScriptedDom::new();
        let captured = a.capture_node_id(a.document());
        let reminted = b.remint_node_id(captured);
        assert!(b.is_live(reminted));
        assert!(!b.is_live(a.document()));
        assert_ne!(a.document(), reminted);
    }

    #[test]
    fn identity_keeps_all_bits_independent_of_pointer_width() {
        assert_eq!(std::mem::size_of::<NodeId>(), 8);
        let mut dom = ScriptedDom::new();
        dom.next_id = u64::from(u32::MAX) + 1;
        let node = dom.try_create_text("wide").unwrap();
        assert_eq!(node.local_index(), 1u64 << 32);
        assert_eq!(node.origin_arena_id(), dom.arena_id());
        assert_eq!(NodeId::try_from_raw(node.raw()), Ok(node));
        assert_eq!(NodeId::try_from_raw(u64::MAX).unwrap().raw(), u64::MAX);
        assert_eq!(
            NodeId::try_from_raw(node.local_index()),
            Err(NodeIdentityError::InvalidRawId)
        );
        assert_eq!(dom.kind(node), NodeKind::Text);
        assert_eq!(dom.opaque_id(node), node.raw());
    }

    #[test]
    fn arena_identity_exhaustion_never_wraps_or_reuses() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let counter = AtomicU32::new(NodeId::MAX_ARENA_ID);
        assert_eq!(next_arena_id(&counter), Ok(NodeId::MAX_ARENA_ID));
        for _ in 0..2 {
            assert_eq!(
                next_arena_id(&counter),
                Err(NodeIdentityError::ArenaExhausted)
            );
            assert_eq!(counter.load(Ordering::Relaxed), NodeId::MAX_ARENA_ID + 1);
        }
    }

    #[test]
    fn node_identity_exhaustion_is_fallible_without_mutating_store() {
        let mut dom = ScriptedDom::new();
        dom.next_id = NodeId::MAX_LOCAL_INDEX;
        let last = dom.try_create_element(qual("last")).unwrap();
        assert_eq!(last.local_index(), NodeId::MAX_LOCAL_INDEX);
        let count = dom.live_node_count();
        assert_eq!(
            dom.try_create_text("overflow"),
            Err(NodeIdentityError::NodeExhausted)
        );
        assert_eq!(
            dom.try_create_document(),
            Err(NodeIdentityError::NodeExhausted)
        );
        assert_eq!(
            dom.try_create_fragment(),
            Err(NodeIdentityError::NodeExhausted)
        );
        assert_eq!(dom.live_node_count(), count);
        assert_eq!(dom.next_id, NodeId::MAX_LOCAL_INDEX + 1);
        assert!(dom.is_live(last));
        assert_eq!(dom.kind(dom.document()), NodeKind::Document);
    }

    #[test]
    #[should_panic(expected = "scripted-dom node identity allocation failed")]
    fn infallible_layout_creation_fails_before_id_wrap() {
        let mut dom = ScriptedDom::new();
        dom.next_id = NodeId::MAX_LOCAL_INDEX + 1;
        LayoutDomMut::create_text(&mut dom, "overflow");
    }

    #[test]
    fn capture_validates_namespace_and_allocated_serial() {
        let mut a = ScriptedDom::new();
        let b = ScriptedDom::new();
        assert_eq!(
            a.try_capture_node_id(b.document()),
            Err(NodeIdentityError::CaptureRequiresTranslation)
        );
        assert_eq!(
            a.try_remint_node_id(NodeId::MAX_LOCAL_INDEX + 1),
            Err(NodeIdentityError::InvalidLocalIndex)
        );
        assert_eq!(
            a.try_remint_node_id(1),
            Err(NodeIdentityError::UnallocatedIdentity)
        );
        let node = a.create_text("retired");
        let capture = a.capture_node_id(node);
        a.collect([]);
        assert!(!a.is_live(node));
        assert_eq!(a.try_capture_node_id(node), Ok(capture));
        assert_eq!(a.try_remint_node_id(capture), Ok(node));
    }

    #[test]
    fn storage_membership_is_distinct_from_birth_identity() {
        let mut source = ScriptedDom::new();
        let mut destination = ScriptedDom::new();
        let node = source.create_text("retained identity");
        let stored = source.nodes.remove(&node.raw()).unwrap();
        assert!(destination.nodes.insert(node.raw(), stored).is_none());
        assert!(!source.is_live(node));
        assert!(destination.is_live(node));
        assert_eq!(destination.kind(node), NodeKind::Text);
        assert_eq!(node.origin_arena_id(), source.arena_id());
        assert_ne!(node.origin_arena_id(), destination.arena_id());
        assert_eq!(
            destination.try_capture_node_id(node),
            Err(NodeIdentityError::CaptureRequiresTranslation)
        );
    }

    #[test]
    fn dangle_contract_churn_across_frames() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();

        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        dom.append_child(root, a);
        dom.append_child(root, b);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        assert!(dom.is_live(root));
        assert!(dom.is_live(a));
        assert!(dom.is_live(b));

        dom.remove(a);
        dom.drain_mutations(&mut drained);
        assert!(!dom.is_live(a));
        assert!(dom.is_live(b));
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![b]);

        dom.remove_child(b);
        dom.drain_mutations(&mut drained);
        assert!(dom.is_live(b), "an orphaned node stays live until dropped");
        assert!(dom.dom_children(root).collect::<Vec<_>>().is_empty());
        dom.append_child(root, b);
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![b]);
        assert!(dom.is_live(b));
    }

    #[test]
    fn is_live_is_false_for_dropped_and_foreign_ids() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let n = dom.create_element(qual("n"));
        dom.append_child(root, n);
        assert!(dom.is_live(n));
        dom.remove(n);
        assert!(!dom.is_live(n));

        let other = ScriptedDom::new();
        let foreign = {
            let mut o = other;
            o.create_element(qual("x"))
        };
        assert!(!dom.is_live(foreign));
    }

    const NO_PINS: [NodeId; 0] = [];

    #[test]
    fn collect_reaps_unpinned_orphans_keeps_pinned_components() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let attached = dom.create_element(qual("attached"));
        dom.append_child(root, attached);

        let parent = dom.create_element(qual("p"));
        let mid = dom.create_element(qual("mid"));
        let leaf = dom.create_element(qual("leaf"));
        dom.append_child(parent, mid);
        dom.append_child(mid, leaf);

        let live_before = dom.live_node_count();
        let pruned = dom.collect(NO_PINS);
        assert_eq!(pruned, 3, "the 3-node orphan subtree is reaped");
        assert_eq!(dom.live_node_count(), live_before - 3);
        assert!(dom.is_live(root) && dom.is_live(attached));
        assert!(!dom.is_live(parent) && !dom.is_live(mid) && !dom.is_live(leaf));

        let parent = dom.create_element(qual("p"));
        let mid = dom.create_element(qual("mid"));
        let leaf = dom.create_element(qual("leaf"));
        dom.append_child(parent, mid);
        dom.append_child(mid, leaf);
        let pruned = dom.collect([leaf]);
        assert_eq!(pruned, 0, "a pin on the leaf spares the whole component");
        assert!(dom.is_live(parent) && dom.is_live(mid) && dom.is_live(leaf));

        assert_eq!(dom.collect(NO_PINS), 3);
        assert!(!dom.is_live(parent) && !dom.is_live(mid) && !dom.is_live(leaf));
    }

    #[test]
    fn collect_bounds_memory_under_churn() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let baseline = dom.live_node_count();

        let mut peak = baseline;
        for _ in 0..500 {
            let host = dom.create_element(qual("host"));
            dom.append_child(root, host);
            for _ in 0..8 {
                let kid = dom.create_element(qual("kid"));
                dom.append_child(host, kid);
            }
            peak = peak.max(dom.live_node_count());
            dom.remove_child(host);
            dom.collect(NO_PINS);
        }

        assert!(dom.next_id > 4000, "ids are monotonic (no reuse)");
        assert_eq!(dom.live_node_count(), baseline, "store plateaus, not grows");
        assert!(
            peak < baseline + 32,
            "peak stays tiny — only one subtree at a time"
        );
    }

    #[test]
    fn idle_collect_reaps_orphans_without_mutations() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let o = dom.create_element(qual("o"));
        dom.append_child(root, o);
        dom.remove_child(o);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        assert!(dom.is_live(o));
        assert_eq!(dom.collect(NO_PINS), 1);
        assert!(!dom.is_live(o));
    }

    #[test]
    fn secondary_document_is_pin_kept() {
        let mut dom = ScriptedDom::new();
        let secondary = dom.create_document();
        let body = dom.create_element(qual("body"));
        dom.append_child(secondary, body);

        assert_eq!(dom.collect([secondary]), 0);
        assert!(dom.is_live(secondary) && dom.is_live(body));

        assert_eq!(dom.collect(NO_PINS), 2);
        assert!(!dom.is_live(secondary) && !dom.is_live(body));
    }

    #[test]
    fn pins_pin_unpin_and_retire() {
        let id = NodeId::from_raw;
        let mut pins = Pins::new();
        assert!(pins.is_empty());

        pins.pin(id(0x10));
        pins.pin(id(0x20));
        pins.pin(id(0x10));
        assert_eq!(pins.len(), 2);
        assert!(pins.is_pinned(id(0x10)));

        assert!(pins.unpin(id(0x20)));
        assert!(!pins.unpin(id(0xAA)));

        pins.pin(id(0x30));
        assert_eq!(pins.retire_dead([id(0x10), id(0x30), id(0xBB)]), 2);
        assert!(pins.is_empty());
    }

    #[test]
    fn pins_clear() {
        let mut pins = Pins::new();
        pins.pin(NodeId::from_raw(1));
        pins.pin(NodeId::from_raw(2));
        assert_eq!(pins.len(), 2);
        pins.clear();
        assert!(pins.is_empty());
    }
}
