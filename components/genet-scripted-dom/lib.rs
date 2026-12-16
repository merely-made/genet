/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Mutable scripted-DOM provider.
//!
//! `ScriptedDom` is the mutable sibling of `genet-static-dom`'s `StaticDocument`:
//! a `NodeId`-keyed arena that implements [`LayoutDom`] (read) and [`LayoutDomMut`]
//! (mutate), recording each structural change as a [`DomMutation`] for the
//! retained Livery document to translate into invalidation. The arena owns the
//! node data; JS reflectors bridge back to it by `NodeId` (via
//! `script-engine-api`'s `make_reflector`/`reflector_data`), so the engine never
//! owns DOM data.
//!
//! Scope (2026-05-23): structural mutation + the mutation stream. The reflector
//! bridge and Livery invalidation consumer now live above this render-neutral
//! arena. `set_inner_html` uses the shared fragment parser.

#![deny(unsafe_code)]

use std::collections::BTreeMap;

use engine_observables_api::{DomArenaStats, DomNodeKindStats};
use genet_static_dom::{StaticDocument, StaticNodeId};
use layout_dom_api::{
    AttributeView, DoctypeView, DomMutation, FormControlEditingValue, FormControlInteractionState,
    FormControlState, FormControlValidity, LayoutDom, LayoutDomMut, LocalName, Namespace,
    NodeKind, QualName, QuirksMode, SelectOptionState, SelectionDirection,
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
pub use custom_elements::{CustomElementState, ReactionCandidate};
mod event_handler_attributes;
pub use event_handler_attributes::HandlerAttributeChange;

mod forms;
mod forms_validation;
pub use forms::{FormControlValueError, activation};
pub use forms_validation::{ValidationMessageCatalog, ValidationMessageKind};
mod forms_editing;
pub use forms_editing::{
    FormEditCommand, FormEditOutcome, form_edit_byte_offset_from_utf16,
    form_edit_utf16_offset_from_byte,
};
pub mod form_encoding;
pub mod html_authoring;
pub mod source_reconcile;
pub mod html_encoding;
pub mod html_source;
mod forms_submission;
pub use forms_submission::{
    FormEntry, FormEntryError, FormEntryValue, FormFile, FormFileBindingIdentity,
    FormFileBindingIdentityError, FormFileId, FormImplicitSubmission,
};
mod forms_directionality;
pub use forms_directionality::{FormDirection, text_directionality};
mod forms_directionality_data;
pub mod parser;
mod serialize;
mod shadow;
pub use shadow::{
    AttachShadowError, ShadowRootInit, ShadowRootMode, SlotAssignmentMode, may_host_shadow_tree,
};

/// Stable node identity, independent of pointer width and current storage owner.
/// The high 24 bits name its allocation arena; the low 40 bits are a monotonic
/// serial within that arena. Moving storage must preserve this whole identity.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NodeId(u64);

/// Identity allocation or capture translation failed before any id was reused.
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

/// A node identity as it travels through a capture journal: the arena that
/// allocated the node, and that arena's allocation serial.
///
/// A bare serial is not an identity. Once adoption moves a node between stores
/// with its identity intact, two arenas can hold the same serial, so a journal
/// that recorded only the serial would replay onto whichever node the replaying
/// arena happens to have allocated at that index. Naming the origin arena makes
/// that unrepresentable: replay either finds the arena in the destination's
/// import registry or refuses.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct CapturedNodeId {
    /// The allocating arena, matching [`NodeId::origin_arena_id`].
    pub arena: u32,
    /// The allocation serial inside `arena`, matching [`NodeId::local_index`].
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

    /// Full opaque identity for layout and native reflectors. Never truncate to usize.
    pub fn raw(self) -> u64 {
        self.0
    }

    /// Allocation provenance, not the arena currently storing the node.
    pub fn origin_arena_id(self) -> u32 {
        (self.0 >> Self::LOCAL_BITS) as u32
    }

    /// Allocation serial. This is not independently a node identity.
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

    /// Reconstruct an opaque candidate identity. This does not assert liveness
    /// or provenance: input boundaries must validate storage membership before
    /// use. Malformed candidates remain inert under `ScriptedDom::is_live`.
    pub fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

// AtomicU32 is available on native and wasm32; neither pointer width nor debug
// assertions change the identity. The exhausted sentinel is never minted.
fn next_arena_id(counter: &std::sync::atomic::AtomicU32) -> Result<u32, NodeIdentityError> {
    use std::sync::atomic::Ordering;
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            (next != 0 && next <= NodeId::MAX_ARENA_ID).then(|| next + 1)
        })
        .map_err(|_| NodeIdentityError::ArenaExhausted)
}

static NEXT_ARENA_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// A tiny deterministic FNV-1a hasher for the node store (G3). std `HashMap`'s
/// `RandomState` is seed-dependent (and its seed is an entropy question on
/// wasm32); fixing the hasher makes the store's iteration order identical on
/// every run and target, so pelt-live's byte-determinism stays airtight even
/// though the store is now a map rather than a dense slab.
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

/// The node store: a *prunable* map from a monotonic node value to its [`Node`].
/// Keys retain the full birth identity even after storage ownership changes.
/// Pruning dead entries bounds memory to live nodes (G3). The fixed hasher avoids
/// randomized hashing; callers must not treat map iteration as document order.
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
    /// Only form_control is in the control-state capture record.
    form_control: Option<FormControlState>,
    indeterminate: bool,
    form_interaction: Option<FormControlInteractionState>,
    selected_files: Vec<FormFile>,
    option_state: Option<SelectOptionState>,
    custom_validity_message: Option<String>,
    /// HTML's custom element state; see `custom_elements.rs`.
    custom_state: CustomElementState,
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
        }
    }
}

struct StoredAttribute {
    name: QualName,
    value: String,
    projection: Option<Box<(QualName, String)>>,
    // Ordinary layout and markup attributes stay in the compact element list.
    // A NodeId is allocated when script first asks for the Attr itself.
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

/// A mutable DOM arena. Nodes live in a prunable [`NodeStore`] keyed by a
/// monotonic id; a pruned id is "gone" (ids are never reused). Memory is bounded
/// to *live* nodes by [`collect`](ScriptedDom::collect) (G3), not to every node
/// ever created.
pub struct ScriptedDom {
    html_decode_options: html_encoding::HtmlDecodeOptions,
    nodes: NodeStore,
    /// Arenas this store has imported nodes from, in adoption order. The
    /// capture/replay translation registry: an identity whose origin arena is
    /// not this arena and not in here is not translatable here, and replay
    /// refuses it rather than reminting it onto a local serial collision.
    imported_arenas: std::collections::BTreeSet<u32>,
    /// Monotonic id counter. The next node's untagged value; never decremented,
    /// so ids are never reused even as the store is pruned.
    next_id: u64,
    /// The primary document root (returned by `document()`) — the sole permanent
    /// mark root for `collect`. Everything else (secondary documents, fragments,
    /// detached subtrees) survives only via reachability from here or the host's
    /// pins, so a dropped secondary document collects like any other orphan.
    root: NodeId,
    /// HTML `img` elements made since the script layer last looked, however
    /// they were made (parser, clone, markup insertion), so each gets its
    /// image request.
    image_births: Vec<NodeId>,
    autofocus: autofocus::Candidates,
    mutations: Vec<DomMutation<NodeId>>,
    reconcile_observation: Option<source_reconcile::ReconcileObservation>,
    /// Absolute sequence number of the first pending mutation. A second
    /// observer can pair this base with [`Self::pending_mutations`] to read new
    /// facts without stealing them from layout and detect a range it missed.
    mutation_base: u64,
    /// The `MutationObserver` view of the same mutation points. Only recorded
    /// while [`set_observing`](Self::set_observing) is on, so a document nobody
    /// observes pays nothing and behaves exactly as before.
    observed: Vec<ObservedMutation>,
    observing: bool,
    /// Whether a document parser is building into this arena. Its open-element
    /// stack holds ids the arena knows nothing about, so while it is set a
    /// replaced subtree is orphaned rather than freed — `documentElement
    /// .innerHTML = ...` from a script the parser is running would otherwise
    /// pull the tree out from under the tree builder's own handles.
    parsing: bool,
    /// The running parser's *stack of open elements*, as a superset narrowed by
    /// `parser_anchor` (see [`ScriptedDom::parser_holds`]), and its form element
    /// pointer. Mirrored from the tree builder at every point script can run.
    ///
    /// A parse is not by itself a reason to refuse a cross-document transfer:
    /// HTML only forbids moving what the tree builder still holds a handle on.
    /// A completed sibling subtree may leave a parsing document.
    parser_open: Vec<NodeId>,
    parser_anchor: Option<NodeId>,
    parser_form: Option<NodeId>,
    /// Index into `observed` where the current coalescing group began. A DOM
    /// operation that is one record to script but several arena mutations
    /// (`replaceChild`) opens a group so the childList records for one target
    /// merge into one.
    observed_group: Option<usize>,
    /// Monotonic counter of **structural** mutations — every write to a node's
    /// parent link. The reflector-identity policy caches each reflector's tree
    /// root and re-derives the cache whenever this moves, so a frame that only
    /// sets attributes or text pays nothing for the cache. Deliberately narrower
    /// than the `DomMutation` sequence number, which also advances on attribute
    /// and character-data facts that cannot move a node between trees.
    structure_epoch: u64,
    /// Shadow-root records, keyed by the shadow root's store key. Empty for
    /// every document that never attaches one, which is what lets the flat-tree
    /// and assignment hooks cost a `HashMap::is_empty` there.
    shadow_roots: std::collections::HashMap<u64, shadow::ShadowRootData>,
    /// Host store key -> its shadow root. The reverse of
    /// [`shadow::ShadowRootData::host`], kept because `shadowRoot` and
    /// `flat_children` both ask host-first.
    shadow_hosts: std::collections::HashMap<u64, NodeId>,
    /// Superset of the live checked radio inputs, kept in step wherever
    /// checkedness, input type or node lifetime changes. Radio reconciliation
    /// scans this instead of walking the document, so a mutation costs time in
    /// the number of checked radios and nothing at all when there are none.
    checked_radios: std::collections::HashSet<NodeId>,
    /// Checked-radio candidates and parent hops examined by radio
    /// reconciliation; a deterministic cost counter for tests.
    radio_scan_visits: std::cell::Cell<u64>,
    /// Slottable store key -> the slot it is assigned to (`assignedSlot`).
    assigned_slots: std::collections::HashMap<u64, NodeId>,
    /// Slot store key -> its assigned nodes, in tree order. The flat tree's hot
    /// read; the per-root table in `ShadowRootData` is the diffing copy.
    slot_assignments: std::collections::HashMap<u64, Vec<NodeId>>,
    /// Slots whose assignment changed since the last drain. The bootstrap fires
    /// one `slotchange` per entry at the end of the microtask checkpoint.
    slot_changes: Vec<NodeId>,
    /// Template element store key -> its contents `DocumentFragment`. The
    /// fragment is parentless and is **not** in the main tree, so no ordinary
    /// walk reaches it; that is exactly what makes template contents inert.
    template_contents: std::collections::HashMap<u64, NodeId>,
    /// Contents fragment store key -> inert owner document. This is a directed
    /// retention edge, not a DOM parent link or a back-reference to the template.
    template_content_owners: std::collections::HashMap<u64, NodeId>,
    /// The one inert `Document` that owns every template's contents fragment,
    /// minted on the first `<template>` and shared by all of them — HTML's
    /// "appropriate template contents owner document", which is what makes
    /// `a.content.ownerDocument === b.content.ownerDocument` true.
    template_document: Option<NodeId>,
    /// Documents in quirks or limited-quirks mode, by store key. Any other
    /// document is in no-quirks mode, as one no parser decided is
    /// (`createHTMLDocument`, an XML document).
    document_modes: std::collections::HashMap<u64, QuirksMode>,
    /// Whether tree and attribute mutators record [`ReactionCandidate`]s. On
    /// once any custom element definition exists; off costs nothing.
    reaction_recording: bool,
    /// Pending custom element reaction candidates, in mutation order.
    reaction_candidates: Vec<ReactionCandidate>,
    /// Pending `on*` content attribute changes for the script binding.
    handler_attribute_changes: Vec<HandlerAttributeChange>,
    /// Unique allocation namespace. Storage may later accept identities born elsewhere.
    arena_id: u32,
}

impl Default for ScriptedDom {
    fn default() -> Self {
        Self::new()
    }
}

/// A spec-shaped mutation fact for the second consumer of the arena's mutation
/// point: `MutationObserver`. [`DomMutation`] is deliberately lossy — it carries
/// what invalidation needs — so the observer view is a parallel typed record
/// written by the same statements, not a re-derivation. `ancestors` is the
/// target's **inclusive** ancestor chain (target first) captured at mutation
/// time, which is what "interested observers" needs and what the live tree can
/// no longer answer once a later mutation moves the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservedMutation {
    /// A `childList` record: children of `target` were added and/or removed.
    ChildList {
        target: NodeId,
        added: Vec<NodeId>,
        removed: Vec<NodeId>,
        previous_sibling: Option<NodeId>,
        next_sibling: Option<NodeId>,
        ancestors: Vec<NodeId>,
    },
    /// An `attributes` record. `old_value` is `None` for a newly added attribute.
    Attributes {
        target: NodeId,
        name: QualName,
        old_value: Option<String>,
        ancestors: Vec<NodeId>,
    },
    /// A `characterData` record for a text or comment node.
    CharacterData {
        target: NodeId,
        old_value: Option<CharacterData>,
        ancestors: Vec<NodeId>,
    },
}

/// A set of node ids to treat as **extra mark roots** for
/// [`ScriptedDom::collect`] — nodes the document tree no longer reaches but that
/// must survive anyway. The host pins a node while script can still reach it (it
/// holds a reflector), so a pinned orphan and its whole connected component are
/// spared; unpinning it makes it collectable. The DOM only sees a pin set; the
/// host's word for these is "reflector pins" (it `pin`s on minting a reflector
/// and `retire`s the ones the engine reports dead). Engine-agnostic — it traffics
/// only in [`NodeId`], naming no engine type.
#[derive(Debug, Default, Clone)]
pub struct Pins {
    pinned: std::collections::HashSet<NodeId>,
}

impl Pins {
    /// An empty pin set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Pin `id` (script can still reach it). Idempotent.
    pub fn pin(&mut self, id: NodeId) {
        self.pinned.insert(id);
    }

    /// Drop the pin for `id`. Returns `true` if it had been pinned (an id never
    /// pinned here is a harmless no-op).
    pub fn unpin(&mut self, id: NodeId) -> bool {
        self.pinned.remove(&id)
    }

    /// Retire a batch of now-dead ids (the host maps the engine's
    /// `drain_dead_reflectors` output through `NodeId::from_raw` first),
    /// unpinning each. Returns how many were actually pinned.
    pub fn retire_dead(&mut self, dead: impl IntoIterator<Item = NodeId>) -> usize {
        dead.into_iter().filter(|id| self.pinned.remove(id)).count()
    }

    /// Whether `id` is currently pinned.
    pub fn is_pinned(&self, id: NodeId) -> bool {
        self.pinned.contains(&id)
    }

    /// The pinned ids — pass to [`ScriptedDom::collect`] as the extra roots.
    pub fn iter(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.pinned.iter().copied()
    }

    /// Number of pinned ids.
    pub fn len(&self) -> usize {
        self.pinned.len()
    }

    /// Whether nothing is pinned.
    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty()
    }

    /// Drop every pin (document teardown).
    pub fn clear(&mut self) {
        self.pinned.clear();
    }
}

impl ScriptedDom {
    /// A fresh document with an empty `Document` root.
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
            // Placeholder; overwritten by the `push` below so the root id
            // carries this document's tag like every other node.
            root: NodeId(0),
            image_births: Vec::new(),
            autofocus: autofocus::Candidates::default(),
            mutations: Vec::new(),
            reconcile_observation: None,
            mutation_base: 0,
            observed: Vec::new(),
            observing: false,
            parsing: false,
            parser_open: Vec::new(),
            parser_anchor: None,
            parser_form: None,
            observed_group: None,
            structure_epoch: 0,
            shadow_roots: std::collections::HashMap::new(),
            shadow_hosts: std::collections::HashMap::new(),
            checked_radios: std::collections::HashSet::new(),
            radio_scan_visits: std::cell::Cell::new(0),
            assigned_slots: std::collections::HashMap::new(),
            slot_assignments: std::collections::HashMap::new(),
            slot_changes: Vec::new(),
            reaction_recording: false,
            reaction_candidates: Vec::new(),
            handler_attribute_changes: Vec::new(),
            template_contents: std::collections::HashMap::new(),
            template_content_owners: std::collections::HashMap::new(),
            template_document: None,
            document_modes: std::collections::HashMap::new(),
            arena_id,
        };
        dom.root = dom.try_push(Node::new(NodeKind::Document))?;
        Ok(dom)
    }

    /// Metadata belongs to each live Document, including secondary documents.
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

    /// The namespace used for new allocations, not an ownership query for a node.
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

    /// Resolve a stable identity only if this store physically contains it.
    /// Birth provenance does not become a permanent storage-owner restriction.
    #[inline]
    fn index(&self, id: NodeId) -> u64 {
        self.try_index(id)
            .expect("NodeId is not stored in this document (foreign or retired)")
    }

    #[inline]
    fn try_index(&self, id: NodeId) -> Option<u64> {
        self.nodes.contains_key(&id.raw()).then_some(id.raw())
    }

    /// Capture this arena's allocation serial, including retired mutation ids.
    /// Imported identities need an explicit capture translation table.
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

    /// Translate a captured serial into this arena's allocation namespace.
    /// Reconstruction does not imply that the node is still live.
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

    /// The arenas this store has imported nodes from, its half of the capture
    /// translation registry.
    pub fn imported_arenas(&self) -> impl Iterator<Item = u32> + '_ {
        self.imported_arenas.iter().copied()
    }

    /// Capture a full identity: the origin arena plus its serial.
    ///
    /// A locally allocated node needs only its serial to be in range. An
    /// imported one must still be physically here, since its serial means
    /// nothing without the arena that minted it; a node this store has never
    /// held and never imported from is refused for explicit translation.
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

    /// Translate a captured identity back into a `NodeId` this store can use.
    ///
    /// Local origins go through the ordinary serial check. An imported origin
    /// is translated only when this store's registry actually records that
    /// arena and still holds the node; an unknown origin refuses with
    /// [`NodeIdentityError::UnknownOriginArena`] instead of reminting a serial
    /// that would resolve to a different live node.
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

    /// Allocate an element with a canonical DOMString name.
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
        self.try_push(node)
    }

    /// Whether `img` elements were made since the last [`Self::take_image_births`].
    pub fn has_image_births(&self) -> bool {
        !self.image_births.is_empty()
    }

    /// The `img` elements made since the last call.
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

    /// Non-consuming view of the pending mutation batch. The returned base is
    /// the absolute sequence number of its first mutation. A retained consumer
    /// whose cursor is below the base knows another consumer drained facts it
    /// had not observed and can take a conservative correctness path.
    pub fn pending_mutations(&self) -> (u64, &[DomMutation<NodeId>]) {
        (self.mutation_base, &self.mutations)
    }

    /// Turn the `MutationObserver` record on or off. Off (the default) is
    /// zero-cost: no record is built and no node is kept alive for one. Turning
    /// it off drops whatever has not been taken.
    pub fn set_observing(&mut self, on: bool) {
        self.observing = on;
        if !on {
            self.observed.clear();
        }
    }

    /// Tell the arena a document parser is building into it. See
    /// [`ScriptedDom::parsing`]: while set, nothing frees a subtree, because
    /// the tree builder holds handles the arena cannot see. Cleared when the
    /// parse ends, after which ordinary collection reclaims whatever the
    /// parser left orphaned.
    pub fn set_parsing(&mut self, on: bool) {
        self.parsing = on;
        if !on {
            self.parser_open.clear();
            self.parser_anchor = None;
            self.parser_form = None;
        }
    }

    /// Mirror the tree builder's held handles into the arena. `open` is the set
    /// of elements the builder created and has not popped; `anchor` is its
    /// current node; `form` its form element pointer.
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

    /// Whether the running parser still holds `id`: it is the form element
    /// pointer, or it is on the stack of open elements.
    ///
    /// The stack is recovered as `created-and-unpopped ∩ inclusive ancestors of
    /// the current node`. Every genuinely open element is an inclusive ancestor
    /// of the current node; a never-pushed element html5ever reports no pop for
    /// (a void element) is not, and so does not protect a completed subtree.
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

    /// Whether the observer record is being written.
    pub fn is_observing(&self) -> bool {
        self.observing
    }

    /// Take the pending observer records. Unlike [`pending_mutations`](Self::pending_mutations)
    /// this is a drain: the observer registry is the only consumer of this view,
    /// and Livery's [`DomMutation`] stream is untouched by it.
    pub fn take_observed(&mut self) -> Vec<ObservedMutation> {
        self.observed_group = None;
        std::mem::take(&mut self.observed)
    }

    /// Open or close a coalescing group. Inside one, childList records naming
    /// the same target merge — the added and removed lists concatenate, the
    /// group keeps the first record's previous sibling and the last one's next
    /// sibling. That is what makes `replaceChild` one record rather than the
    /// insert and the remove it is built from.
    pub fn set_observer_group(&mut self, on: bool) {
        self.observed_group = if on && self.observing {
            Some(self.observed.len())
        } else {
            None
        };
    }

    /// The target's inclusive ancestor chain, target first.
    fn ancestor_chain(&self, node: NodeId) -> Vec<NodeId> {
        let mut chain = vec![node];
        let mut cursor = node;
        while let Some(parent) = self.node(cursor).parent {
            chain.push(parent);
            cursor = parent;
        }
        chain
    }

    /// The implicit removal of a node from its former parent when it is
    /// inserted elsewhere. It is a record of its own even inside a group: the
    /// spec queues it before the group's own record, not merged into it.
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

    /// Free `node`'s subtree unless an observer is watching. A record naming a
    /// removed node must be able to hand that node to script, so while observing
    /// the subtree is only orphaned; [`collect`](Self::collect) reclaims it once
    /// nothing reaches it.
    fn release_subtree(&mut self, node: NodeId) {
        // A pending reaction candidate can name a removed custom element, so
        // while reactions are recorded the subtree waits for collection too.
        if !self.observing && !self.parsing && !self.reaction_recording {
            self.drop_subtree(node);
        }
    }

    /// DOM `removeChild`: orphan `child` from its parent but keep it (and its
    /// subtree) alive and re-insertable, recording a [`DomMutation::Removed`].
    /// Unlike [`LayoutDomMut::remove`](layout_dom_api::LayoutDomMut::remove), which
    /// also drops the subtree — script may hold a reference to a removed node and
    /// re-insert it, so the scripted DOM orphans rather than frees.
    pub fn remove_child(&mut self, child: NodeId) {
        let former_parent = self.node(child).parent;
        let seeds: Vec<_> = former_parent.into_iter().chain([child]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        let previous = self.sibling(child, -1);
        let next = self.sibling(child, 1);
        let was_connected = self.reaction_recording && self.is_connected(child);
        self.detach(child);
        if former_parent.is_some() {
            self.prune_autofocus();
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

    /// Look up a stored attribute by its exact namespace and local-name keys.
    pub fn attribute_key(&self, id: NodeId, ns: &Namespace, local: &LocalName) -> Option<&str> {
        self.node(id)
            .attrs
            .iter()
            .find(|a| &a.name.ns == ns && &a.name.local == local)
            .map(|a| a.value.as_str())
    }

    /// Walk the canonical names and values used by DOM selectors and serialization.
    pub fn attribute_keys(&self, id: NodeId) -> impl Iterator<Item = AttributeView<'_>> {
        self.node(id).attrs.iter().map(|a| AttributeView {
            name: &a.name,
            value: &a.value,
        })
    }

    /// Exact DOMString backing, before conversion to layout's scalar text.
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

    /// Implement the DOM `textContent` setter without leaving parsed text
    /// children behind. Text and comment nodes change their own character data;
    /// container nodes replace their descendants with one new text node (or no
    /// child for the empty string), so every layout consumer observes the same
    /// tree as script. Document and DocumentType setters do nothing.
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

        let radio_before = self.snapshot_radio_associations(&[node]);
        let was_connected = self.reaction_recording && self.is_connected(node);
        let existing = std::mem::take(&mut self.node_mut(node).children);
        let removed = existing.clone();
        for child in existing {
            self.node_mut(child).parent = None;
            self.structure_epoch += 1;
            // Replacement detaches like removeChild: a reflector or queued
            // record can still retain this subtree. Only collect sees all pins.
            if was_connected {
                self.record_disconnected(child);
            }
        }
        self.prune_autofocus();
        self.node_mut(node).text = None;
        let mut added = Vec::new();
        if !data.scalar_text().is_empty() {
            let text = self.create_text_data(data);
            self.attach_silent(node, text);
            added.push(text);
        }
        self.record_source_sensitive_mutation(DomMutation::SubtreeReplaced { node });
        self.record_child_list(node, added, removed.clone(), None, None);
        self.reassign_for(node);
        self.form_control_children_changed(node);
        let seeds: Vec<_> = std::iter::once(node)
            .chain(removed.iter().copied())
            .collect();
        self.reconcile_radio_associations(&radio_before, &seeds);
    }

    /// Create a detached `Document` node (a second document, for
    /// `DOMImplementation.createDocument` / `createHTMLDocument`). Lives in the same
    /// store as the primary document, so `NodeId`s stay globally unique. It is
    /// **pin-kept**, not a permanent root (G3): while script holds a reflector to
    /// it (or anything in it) the host pins it and `collect` spares the whole
    /// component; once script drops it, it collects like any other orphan.
    pub fn create_document(&mut self) -> NodeId {
        self.push(Node::new(NodeKind::Document))
    }

    /// `document`'s mode (HTML's quirks mode).
    pub fn quirks_mode_of(&self, document: NodeId) -> QuirksMode {
        self.try_index(document)
            .and_then(|key| self.document_modes.get(&key).copied())
            .unwrap_or(QuirksMode::NoQuirks)
    }

    /// Set `document`'s mode, as its parser decides it from the doctype.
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

    pub fn create_text_data(&mut self, data: CharacterData) -> NodeId {
        self.try_create_text_data(data)
            .expect("scripted-dom node identity allocation failed")
    }

    /// Create a detached `Comment` node carrying `data`.
    pub fn create_comment(&mut self, data: &str) -> NodeId {
        self.create_comment_data(data.into())
    }

    pub fn create_comment_data(&mut self, data: CharacterData) -> NodeId {
        let mut node = Node::new(NodeKind::Comment);
        node.text = Some(data);
        self.push(node)
    }

    /// Create a detached `ProcessingInstruction` node. The target lives in
    /// `name` (it is `nodeName`) and the data in `text`, so the character-data
    /// readers and writers already reach it.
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

    /// Create a detached `DocumentFragment` node (a parentless container).
    pub fn create_fragment(&mut self) -> NodeId {
        self.push(Node::new(NodeKind::DocumentFragment))
    }

    /// Create a detached `CDATASection` node carrying `data`. Only XML documents
    /// may hold one; the caller enforces that.
    pub fn create_cdata_section(&mut self, data: &str) -> NodeId {
        self.create_cdata_section_data(data.into())
    }

    pub fn create_cdata_section_data(&mut self, data: CharacterData) -> NodeId {
        let mut node = Node::new(NodeKind::CdataSection);
        node.text = Some(data);
        self.push(node)
    }

    /// Create a detached `DocumentType` node. The name lives in `text` (which is
    /// what the html5ever serializer already reads for a doctype) and the two
    /// external identifiers ride in `attrs` under the reserved names below, so no
    /// per-node storage is added for a node kind a document has at most one of.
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

    /// The stored `QualName` of the attribute on `id` whose **qualified** name is
    /// `qname` — what `getAttribute` / `removeAttribute` match on, as opposed to
    /// the namespace + local pair `LayoutDom::attribute` takes.
    pub fn attribute_qual_name(&self, id: NodeId, qname: &str) -> Option<QualName> {
        self.node(id)
            .attrs
            .iter()
            .map(StoredAttribute::scalar_name)
            .find(|name| qualified_name(name) == qname)
            .cloned()
    }

    /// Resolve an exact qualified-name key on this element.
    pub fn attribute_qual_name_key(&self, id: NodeId, qname: &str) -> Option<QualName> {
        self.node(id)
            .attrs
            .iter()
            .find(|entry| qualified_name(&entry.name) == qname)
            .map(|entry| entry.name.clone())
    }

    /// Every attribute on `id` as (namespace, prefix, local name), in insertion
    /// order — the shape a `NamedNodeMap` enumerates.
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

    /// Snapshot the ordered canonical names before reentering a script engine.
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

    /// The script-visible name of a named node, including an Attr or PI.
    pub fn qualified_node_name(&self, id: NodeId) -> Option<&QualName> {
        let node = self.node(id);
        node.scalar_name.as_deref().or(node.name.as_ref())
    }

    /// Return the canonical name, including code units outside scalar Unicode.
    pub fn qualified_node_name_key(&self, id: NodeId) -> Option<&QualName> {
        self.node(id).name.as_ref()
    }

    /// Rebuild a fresh document from serialized document children (the same
    /// shape `inner_html(document())` emits for capture).
    pub fn from_serialized_document(html: &str) -> Self {
        let src = StaticDocument::parse(html);
        let mut dom = Self::new();
        let children: Vec<StaticNodeId> = src.dom_children(src.document()).collect();
        for child in children {
            let copied = dom.copy_fragment_node(&src, child);
            dom.attach_silent(dom.root, copied);
            dom.connect_autofocus(copied);
        }
        let root = dom.root;
        dom.set_quirks_mode(root, LayoutDom::quirks_mode(&src));
        dom.mutations.clear();
        dom
    }

    /// Import exactly one serialized subtree as a detached node.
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

    /// Parse legacy markup into a detached fragment in the context's arena.
    /// `None` represents an XML well-formedness error.
    pub fn parse_markup_fragment(
        &mut self,
        context: NodeId,
        source: &str,
        quirks_mode: QuirksMode,
        is_html: bool,
        scripting: bool,
    ) -> Option<NodeId> {
        self.parse_fragment_input(context, source, quirks_mode, is_html, scripting, false)
    }

    fn replace_html(&mut self, node: NodeId, html: &str) {
        // Parse via the static parser (a LayoutDom) and copy the explicitly
        // wrapped <body> children in. The wrapper keeps metadata elements such
        // as <style> in the fragment body; parsing a bare string as a complete
        // document would move leading metadata into the synthesized <head>.
        let source = format!("<!doctype html><html><body>{html}</body></html>");
        // Fragment source: `innerHTML` must not realize `<template
        // shadowrootmode>` into a shadow root (only the document parser and
        // `setHTMLUnsafe` do).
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

    /// Install the children of a freshly parsed fragment as a single mutation.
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
        // Orphan the current children; the single SubtreeReplaced covers it.
        let radio_before = self.snapshot_radio_associations(&[node]);
        let was_connected = self.reaction_recording && self.is_connected(node);
        let existing = std::mem::take(&mut self.node_mut(node).children);
        let removed = existing.clone();
        for child in existing {
            self.node_mut(child).parent = None;
            self.structure_epoch += 1;
            // Keep retained descendants available until pin-aware collection.
            if was_connected {
                self.record_disconnected(child);
            }
        }
        self.prune_autofocus();
        for &child in &added {
            self.attach_silent(node, child);
            self.connect_autofocus(child);
        }
        self.record_source_sensitive_mutation(DomMutation::SubtreeReplaced { node });
        self.record_child_list(node, added.clone(), removed.clone(), None, None);
        self.reassign_for(node);
        self.form_control_children_changed(node);
        let seeds: Vec<_> = std::iter::once(node)
            .chain(removed.iter().copied())
            .chain(added.iter().copied())
            .collect();
        self.reconcile_radio_associations(&radio_before, &seeds);
    }

    /// Parse script input in its actual context. XML rejects unpaired units before mutations.
    pub fn parse_dom_fragment(
        &mut self,
        context: NodeId,
        units: &[u16],
        quirks_mode: QuirksMode,
        is_html: bool,
        scripting: bool,
    ) -> Option<NodeId> {
        if !is_html {
            return self.parse_markup_fragment(
                context,
                &String::from_utf16(units).ok()?,
                quirks_mode,
                false,
                scripting,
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
    ) -> Option<NodeId> {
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
            // Nearest declarations win. An element's qualified name also supplies
            // a binding, including for elements created through createElementNS.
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
            StaticDocument::parse_xml_fragment(source, namespaces)?
        };
        let root = parsed.document_element()?;
        let fragment = self.create_fragment();
        for child in parsed.dom_children(root) {
            let copied = self.copy_fragment_node_with(&parsed, child, encoded);
            self.attach_silent(fragment, copied);
        }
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
        // Every allocation path (create, clone, import) passes here.
        let image = node
            .name
            .as_ref()
            .is_some_and(|name| name.ns == markup5ever::ns!(html) && &*name.local == "img");
        assert!(
            self.nodes.insert(id.raw(), node).is_none(),
            "node identity reuse"
        );
        if image {
            self.image_births.push(id);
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
        let pos = kids.iter().position(|&c| c == id)?;
        let target = pos as isize + delta;
        if target < 0 {
            return None;
        }
        kids.get(target as usize).copied()
    }

    /// Unlink `child` from its current parent (no mutation recorded).
    fn detach(&mut self, child: NodeId) {
        if let Some(parent) = self.node(child).parent {
            let kids = &mut self.node_mut(parent).children;
            if let Some(pos) = kids.iter().position(|&c| c == child) {
                kids.remove(pos);
            }
        }
        self.node_mut(child).parent = None;
        self.structure_epoch += 1;
    }

    /// The shared tree surgery behind `insert_before` / `move_before`: detach
    /// `child`, re-link it under `parent` before `reference` (no mutation
    /// recorded — the callers record what the operation *means*). The insertion
    /// index resolves *after* detaching (so a move within the same parent
    /// reflects the post-detach positions); a missing or non-child reference
    /// falls back to append.
    fn attach_at(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        self.detach(child);
        self.node_mut(child).parent = Some(parent);
        self.structure_epoch += 1;
        let idx = reference.and_then(|r| self.node(parent).children.iter().position(|&c| c == r));
        let kids = &mut self.node_mut(parent).children;
        match idx {
            Some(i) => kids.insert(i, child),
            None => kids.push(child),
        }
    }

    /// Free a node and its whole subtree (entries removed from the store).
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
        self.nodes.remove(&i);
    }

    /// Mark-sweep collection (G3 dangle contract). Prune every node not reachable
    /// — by **undirected** walk over parent + child edges — from a document root
    /// or one of `extra_roots`. `extra_roots` are the host's live-reflector pins
    /// ([`ReflectorPins`](../genet_scripted/struct.ReflectorPins.html)); passing
    /// them keeps a pinned orphan's whole connected component alive (JS can walk
    /// `parentNode` up and children down and re-insert any of it). The DOM stays
    /// pin-agnostic — it takes extra roots, not reflector knowledge. Returns the
    /// number of nodes pruned.
    ///
    /// Idempotent and cheap to call often: the host drives it at the
    /// `drain_mutations` boundary, on an idle tick, and right after an unpin.
    pub fn collect(&mut self, extra_roots: impl IntoIterator<Item = NodeId>) -> usize {
        // Mark: undirected reachability from the primary document root + extra
        // roots (secondary documents and fragments survive only via the pins).
        let mut marked: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut stack: Vec<u64> = Vec::new();
        self.seed_mark(self.root, &mut marked, &mut stack);
        for r in extra_roots {
            self.seed_mark(r, &mut marked, &mut stack);
        }
        // A queued reaction will hand its node to script (G5 lifetime).
        let pending: Vec<NodeId> = self.reaction_candidates.iter().map(|c| c.node()).collect();
        for r in pending {
            self.seed_mark(r, &mut marked, &mut stack);
        }
        while let Some(v) = stack.pop() {
            // This node's neighbours (parent + children) as owned ids, dropping
            // the store borrow before recursing.
            // Neighbours are parent + children **plus the shadow edge**: a
            // shadow root is not its host's child, so without the edge a live
            // host would sweep its own shadow tree (and a pinned node inside a
            // shadow tree would not keep its host alive).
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

        // Sweep: prune every unmarked entry.
        let before = self.nodes.len();
        self.nodes.retain(|k, _| marked.contains(k));
        let pruned = before - self.nodes.len();
        self.prune_shadow_tables();
        self.prune_template_tables();
        let nodes = &self.nodes;
        self.document_modes.retain(|key, _| nodes.contains_key(key));
        self.checked_radios
            .retain(|id| nodes.contains_key(&id.raw()));
        pruned
    }

    /// The structural-mutation counter (see [`structure_epoch`] on the struct).
    /// A consumer that caches anything derived from the parent links — the
    /// reflector-identity policy's tree-root cache — holds this alongside the
    /// cache and rebuilds when it moves.
    ///
    /// [`structure_epoch`]: Self::structure_epoch
    pub fn structure_epoch(&self) -> u64 {
        self.structure_epoch
    }

    /// The reflector's opaque root, following parent, attribute owner, and
    /// shadow host links. The DOM-facing parent and root keep their tree-only
    /// meaning. Returns `None` if `id` is no longer live.
    pub fn tree_root(&self, id: NodeId) -> Option<NodeId> {
        let mut cursor = self.try_index(id).filter(|i| self.nodes.contains_key(i))?;
        let mut out = id;
        // Bounded by tree depth; the store is acyclic by construction. A shadow
        // root has no parent, so the walk continues through its **host**: a
        // shadow tree hangs off its host, and the reflector-identity policy
        // needs every wrapper in it to share the host's opaque root, or a
        // connected component's wrappers would split into two liveness groups.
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

    /// The number of live nodes currently in the store. Bounded by `collect`
    /// (G3), not by total nodes ever created — a diagnostic for the host and the
    /// regression signal for the bounded-memory churn test.
    pub fn live_node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Cheap live counts plus a rough byte estimate for the DOM arena.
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
                // A `CDATASection` is a `Text` in the DOM's own hierarchy, and
                // the observable stats have no separate counter for it.
                NodeKind::Text | NodeKind::CdataSection => node_kinds.text += 1,
                NodeKind::Comment => node_kinds.comments += 1,
                NodeKind::ProcessingInstruction => node_kinds.processing_instructions += 1,
                // A shadow root **is** a DocumentFragment in the DOM's own
                // hierarchy (nodeType 11); the observable stats have no separate
                // counter, so it counts as one.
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

    /// Mark `id`'s store key live (if it resolves to a live node here) and queue
    /// it for the `collect` walk. Skips foreign/dead ids and already-marked ones.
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

    /// Link `child` under `parent` without recording a mutation. Used while
    /// building a parsed subtree, which is covered by one `SubtreeReplaced`.
    fn attach_silent(&mut self, parent: NodeId, child: NodeId) {
        self.node_mut(child).parent = Some(parent);
        self.structure_epoch += 1;
        self.node_mut(parent).children.push(child);
    }

    /// Deep-copy a node from a parsed [`StaticDocument`] into this arena (silent),
    /// returning the new id.
    fn copy_fragment_node(&mut self, src: &StaticDocument, sid: StaticNodeId) -> NodeId {
        self.copy_fragment_node_with(src, sid, false)
    }

    fn copy_fragment_node_with(
        &mut self,
        src: &StaticDocument,
        sid: StaticNodeId,
        encoded: bool,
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
                if node.option_state.is_some() {
                    node.option_state.as_mut().unwrap().selected = node.attrs.iter().any(|entry| {
                        entry.name.ns == markup5ever::ns!()
                            && entry.name.local.as_str() == "selected"
                    });
                }
                let id = self.push(node);
                self.record_handler_attributes_of(id);
                id
            },
            kind @ (NodeKind::Text | NodeKind::Comment | NodeKind::CdataSection) => {
                let mut node = Node::new(kind);
                node.text = src.text(sid).map(|text| CharacterData::from_key(&key(text)));
                self.push(node)
            },
            NodeKind::ProcessingInstruction => {
                let target = src
                    .element_name(sid)
                    .map(|q| q.local.as_str().to_string())
                    .unwrap_or_default();
                self.create_processing_instruction(&target, src.text(sid).unwrap_or(""))
            },
            NodeKind::Doctype => match src.doctype_data(sid) {
                Some(d) => self.create_doctype(d.name, d.public_id, d.system_id),
                None => self.create_doctype("html", "", ""),
            },
            other => self.push(Node::new(other)),
        };
        let children: Vec<StaticNodeId> = src.dom_children(sid).collect();
        for child in children {
            let copied = self.copy_fragment_node_with(src, child, encoded);
            self.attach_silent(new, copied);
        }
        // A `<template>`'s contents and an element's shadow root are not among
        // its children, so the child loop above cannot reach them. Without this
        // an `innerHTML` that parsed a template would produce an element whose
        // `content` is empty, and the declarative pass would have nothing to
        // move into the shadow root it then built.
        if let Some(contents) = src.template_contents(sid) {
            let dst_contents = self.ensure_template_contents(new);
            for child in src.dom_children(contents).collect::<Vec<_>>() {
                let copied = self.copy_fragment_node_with(src, child, encoded);
                self.attach_silent(dst_contents, copied);
            }
        }
        if let Some(root) = src.shadow_root(sid) {
            let init = src.shadow_init(sid).unwrap_or_default();
            let dst_root = self.install_shadow_root(new, init, true);
            for child in src.dom_children(root).collect::<Vec<_>>() {
                let copied = self.copy_fragment_node_with(src, child, encoded);
                self.attach_silent(dst_root, copied);
            }
            self.reassign_slots(dst_root);
        }
        if self.node(new).form_control.is_some() {
            self.reset_form_control(new);
        }
        new
    }

    /// The `<body>` element of a `parse_document`-parsed fragment, if present.
    fn fragment_body(doc: &StaticDocument) -> Option<StaticNodeId> {
        let html = doc.document_element()?;
        doc.dom_children(html).find(|&c| {
            doc.element_name(c)
                .is_some_and(|q| q.local.as_str() == "body")
        })
    }
}

/// Reserved `attrs` keys carrying a doctype's external identifiers (see
/// [`ScriptedDom::create_doctype`]). Not attribute names any element can hold:
/// a doctype is not an element and never reaches the cascade.
const DOCTYPE_PUBLIC_ID: &str = "__publicId";
const DOCTYPE_SYSTEM_ID: &str = "__systemId";

/// An attribute's qualified name (`prefix:local`, or just `local`).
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

    fn option_selected_state(&self, id: NodeId) -> Option<SelectOptionState> {
        self.node(id).option_state
    }

    fn form_control_form_owner(&self, id: NodeId) -> Option<NodeId> {
        ScriptedDom::form_control_form_owner(self, id)
    }

    fn form_control_custom_validity_message(&self, id: NodeId) -> Option<String> {
        ScriptedDom::form_control_custom_validity_message(self, id)
    }

    fn document(&self) -> NodeId {
        self.root
    }

    fn quirks_mode(&self) -> QuirksMode {
        self.quirks_mode_of(self.root)
    }

    /// The dangle-contract liveness check (see [`LayoutDom::is_live`]). Live iff
    /// the id belongs to this document and still has an entry in the store
    /// (attached or orphaned-but-kept); a dropped or collected node has no entry.
    /// Never panics, unlike the read accessors.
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
        // Layout consumes the full identity after validating live storage membership.
        let _ = self.index(id);
        id.raw()
    }

    fn element_name(&self, id: NodeId) -> Option<&QualName> {
        let node = self.node(id);
        (node.kind != NodeKind::Attribute)
            .then_some(node.scalar_name.as_deref().or(node.name.as_ref()))
            .flatten()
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
        // Spec observability: appending an in-tree node is a remove + insert,
        // and the former parent's consumers must hear the removal. The detach
        // used to be silent here. (moveBefore plan S1.)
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
            self.prune_autofocus();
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
    }

    fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        // As in `append_child`: an in-tree insert is a remove + insert, both
        // observable. State preservation is `move_before`'s contract, not this
        // one's. (moveBefore plan S1.)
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
            self.prune_autofocus();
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
    }

    fn move_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        let from_parent = self.node(child).parent;
        let former_select = self.option_select_ancestor(child);
        let destination_select = if self.html_name(parent) == Some("select") {
            Some(parent)
        } else {
            self.option_select_ancestor(parent)
        };
        // Spec pre-move step: a reference of the moving node itself means
        // "before my own next sibling", i.e. stay in place.
        let reference = if reference == Some(child) {
            self.sibling(child, 1)
        } else {
            reference
        };
        // A move resolving to the current position is a no-op: nothing moves,
        // nothing is recorded (and per spec, no state resets either).
        if from_parent == Some(parent) && self.sibling(child, 1) == reference {
            return;
        }
        let seeds: Vec<_> = from_parent.into_iter().chain([parent, child]).collect();
        let radio_before = self.snapshot_radio_associations(&seeds);
        let was_previous = self.sibling(child, -1);
        let was_next = self.sibling(child, 1);
        // No definition captures connectedMoveCallback yet, so a move owes the
        // disconnected and connected fallback pair HTML specifies.
        let was_connected = self.reaction_recording && self.is_connected(child);
        self.attach_at(parent, child, reference);
        if was_connected {
            self.record_disconnected(child);
        }
        if self.reaction_recording && self.is_connected(child) {
            self.record_connected(child);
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
            // A disconnected node has no subtree state to preserve; record the
            // plain insert this actually is. (The DOM-level `moveBefore` throws
            // there; this layout-side contract stays total.)
            None => self.record_source_sensitive_mutation(DomMutation::Inserted {
                node: child,
                parent,
            }),
        }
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
        out.append(&mut self.mutations);
    }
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

        // Read surface reflects the mutations.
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

        // Mutation stream: 2 inserts + 1 attribute change, then drained empty.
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
        // Nothing pins the secondary document, so it collects with its mode.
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
        // Off by default: the second view records nothing.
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
        // The second append sees `a` as its previous sibling.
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
        // Taking is a drain, and Livery's own stream still carries every fact.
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
        // While observing, a replaced subtree is orphaned rather than freed, so
        // the record can still hand the removed node to script.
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

        // Discard setup mutations so the assertion covers only the setter.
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
        dom.drain_mutations(&mut drained); // clear the append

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
        // <p>hi</p> — the <p> has a single text child "hi".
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
        dom.drain_mutations(&mut drained); // clear the two inserts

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
        dom.drain_mutations(&mut drained); // clear the two appends

        // Insert b before c → [a, b, c].
        let b = dom.create_element(qual("b"));
        dom.insert_before(root, b, Some(c));
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![a, b, c]);
        assert_eq!(dom.parent(b), Some(root));

        // reference = None appends → [a, b, c, d].
        let d = dom.create_element(qual("d"));
        dom.insert_before(root, d, None);
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![a, b, c, d]);

        // A reference that isn't a child of root falls back to append → [a, b, c, d, e].
        let orphan = dom.create_element(qual("orphan"));
        let e = dom.create_element(qual("e"));
        dom.insert_before(root, e, Some(orphan));
        assert_eq!(
            dom.dom_children(root).collect::<Vec<_>>(),
            vec![a, b, c, d, e]
        );

        // Each insert recorded exactly one Inserted under root (all three
        // children were detached fresh nodes, so no Removed accompanies them).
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
        // Re-inserting an in-tree node is a remove + insert, both observable —
        // the former parent's consumers must hear the child left. (moveBefore
        // plan S1: this detach used to be silent.)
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

        // One Moved record: not a Removed + Inserted pair, so consumers may
        // keep the subtree's retained state.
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

        // Reorder: move c before a → [c, a, b], one Moved with equal parents.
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

        // A move to the current position records nothing: before its own next
        // sibling, before itself (the spec pre-move step), and a last child
        // "moved" to append.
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
        dom.drain_mutations(&mut drained); // clear the append + set

        // Removing a present attribute drops it and records the old value.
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

        // Removing an absent attribute is a no-op and records nothing.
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
        dom.drain_mutations(&mut drained); // clear the insert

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

    // --- G0: the document fence ---------------------------------------------

    #[test]
    fn secondary_root_is_same_document() {
        // `create_document` mints a second root in the *same* arena (same tag),
        // so cross-using ids between the two roots must not trip the fence.
        let mut dom = ScriptedDom::new();
        let primary = dom.document();
        let secondary = dom.create_document();
        let div = dom.create_element(qual("div"));
        dom.append_child(secondary, div);
        assert_eq!(dom.parent(div), Some(secondary));
        assert_ne!(primary, secondary);
        // Both roots resolve without panicking.
        assert_eq!(dom.kind(primary), NodeKind::Document);
        assert_eq!(dom.kind(secondary), NodeKind::Document);
    }

    /// Storage membership is enforced on release and wasm as well as debug.
    #[test]
    #[should_panic(expected = "not stored in this document")]
    fn cross_document_node_id_panics() {
        let mut a = ScriptedDom::new();
        let b = ScriptedDom::new();
        let id_in_a = a.create_element(qual("div"));
        // `id_in_a` carries a's tag; resolving it against b trips the fence.
        let _ = b.kind(id_in_a);
    }

    #[test]
    fn distinct_documents_get_distinct_tags() {
        let a = ScriptedDom::new();
        let b = ScriptedDom::new();
        // Roots share the arena index (0) but differ in the tagged high bits.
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
        // Direct fixture movement tests key semantics, not a DOM adoption API.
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

    // --- G2: the dangle contract (is_live) ----------------------------------

    /// The contract under create/remove/re-query across frames (the slab
    /// implementation G3 must preserve, allocator aside). Attached → live;
    /// dropped → dead; orphaned-but-kept → still live; cross-document → not live.
    #[test]
    fn dangle_contract_churn_across_frames() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();

        // Frame 1: build a small tree, drain the mutations (the frame boundary).
        let a = dom.create_element(qual("a"));
        let b = dom.create_element(qual("b"));
        dom.append_child(root, a);
        dom.append_child(root, b);
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        // Attached ids are live.
        assert!(dom.is_live(root));
        assert!(dom.is_live(a));
        assert!(dom.is_live(b));

        // Frame 2: `remove` drops `a`'s subtree. Its id is now dead, and a
        // re-query of the tree no longer contains it.
        dom.remove(a);
        dom.drain_mutations(&mut drained);
        assert!(!dom.is_live(a));
        assert!(dom.is_live(b));
        assert_eq!(dom.dom_children(root).collect::<Vec<_>>(), vec![b]);

        // Frame 3: `remove_child` orphans `b` but keeps it — still live and
        // re-insertable (the orphan semantics the gc-arena refit must honor).
        dom.remove_child(b);
        dom.drain_mutations(&mut drained);
        assert!(dom.is_live(b), "an orphaned node stays live until dropped");
        assert!(dom.dom_children(root).collect::<Vec<_>>().is_empty());
        dom.append_child(root, b); // re-insert the orphan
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

        // An id from another document is not live here (no panic — `is_live` is
        // the non-asserting check, unlike the read accessors).
        let other = ScriptedDom::new();
        let foreign = {
            let mut o = other;
            o.create_element(qual("x"))
        };
        assert!(!dom.is_live(foreign));
    }

    // --- G3: mark-sweep collection ------------------------------------------

    const NO_PINS: [NodeId; 0] = [];

    /// `collect` keeps the attached tree and reaps an unpinned orphan, but spares
    /// a pinned orphan *and its whole connected component* (undirected mark).
    #[test]
    fn collect_reaps_unpinned_orphans_keeps_pinned_components() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let attached = dom.create_element(qual("attached"));
        dom.append_child(root, attached);

        // An orphan subtree: parent -> mid -> leaf, all detached from the document.
        let parent = dom.create_element(qual("p"));
        let mid = dom.create_element(qual("mid"));
        let leaf = dom.create_element(qual("leaf"));
        dom.append_child(parent, mid);
        dom.append_child(mid, leaf);

        // With no pins, the orphan subtree is unreachable → collected; the
        // attached tree survives.
        let live_before = dom.live_node_count();
        let pruned = dom.collect(NO_PINS);
        assert_eq!(pruned, 3, "the 3-node orphan subtree is reaped");
        assert_eq!(dom.live_node_count(), live_before - 3);
        assert!(dom.is_live(root) && dom.is_live(attached));
        assert!(!dom.is_live(parent) && !dom.is_live(mid) && !dom.is_live(leaf));

        // Rebuild the orphan and pin only the *deep* leaf: the undirected mark
        // must keep the leaf's ancestors too (JS can walk parentNode up).
        let parent = dom.create_element(qual("p"));
        let mid = dom.create_element(qual("mid"));
        let leaf = dom.create_element(qual("leaf"));
        dom.append_child(parent, mid);
        dom.append_child(mid, leaf);
        let pruned = dom.collect([leaf]); // pin the leaf
        assert_eq!(pruned, 0, "a pin on the leaf spares the whole component");
        assert!(dom.is_live(parent) && dom.is_live(mid) && dom.is_live(leaf));

        // Drop the pin → the component is now collectable.
        assert_eq!(dom.collect(NO_PINS), 3);
        assert!(!dom.is_live(parent) && !dom.is_live(mid) && !dom.is_live(leaf));
    }

    /// The bounded-memory property: sustained create/remove-child/collect cycles
    /// plateau the store, where the never-reuse slab would grow without bound.
    #[test]
    fn collect_bounds_memory_under_churn() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let baseline = dom.live_node_count();

        let mut peak = baseline;
        for _ in 0..500 {
            // Attach a small subtree, then orphan it and collect (no pins) — the
            // SPA churn shape: create nodes, detach them, JS drops the reflectors.
            let host = dom.create_element(qual("host"));
            dom.append_child(root, host);
            for _ in 0..8 {
                let kid = dom.create_element(qual("kid"));
                dom.append_child(host, kid);
            }
            peak = peak.max(dom.live_node_count());
            dom.remove_child(host); // orphan the whole subtree
            dom.collect(NO_PINS); // reap it
        }

        // Monotonic ids kept climbing, but the store is back to baseline — bounded.
        assert!(dom.next_id > 4000, "ids are monotonic (no reuse)");
        assert_eq!(dom.live_node_count(), baseline, "store plateaus, not grows");
        assert!(
            peak < baseline + 32,
            "peak stays tiny — only one subtree at a time"
        );
    }

    /// A quiet document (no further mutations) still reaps orphans on an idle
    /// `collect` — the backgrounded-SPA case.
    #[test]
    fn idle_collect_reaps_orphans_without_mutations() {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let o = dom.create_element(qual("o"));
        dom.append_child(root, o);
        dom.remove_child(o); // orphan; no pin
        let mut drained = Vec::new();
        dom.drain_mutations(&mut drained);

        // No mutations happen now; an idle collect still reaps the orphan.
        assert!(dom.is_live(o));
        assert_eq!(dom.collect(NO_PINS), 1);
        assert!(!dom.is_live(o));
    }

    /// A `create_document` secondary is pin-kept (G3 carve-out #3): while pinned
    /// its whole subtree survives `collect`; once the pin drops, it collects like
    /// any other orphan (a dropped `createHTMLDocument` no longer leaks).
    #[test]
    fn secondary_document_is_pin_kept() {
        let mut dom = ScriptedDom::new();
        let secondary = dom.create_document();
        let body = dom.create_element(qual("body"));
        dom.append_child(secondary, body);

        // Pinned (script holds it) → the whole secondary component survives.
        assert_eq!(dom.collect([secondary]), 0);
        assert!(dom.is_live(secondary) && dom.is_live(body));

        // Dropped (no pin) → it collects.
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
        pins.pin(id(0x10)); // idempotent
        assert_eq!(pins.len(), 2);
        assert!(pins.is_pinned(id(0x10)));

        assert!(pins.unpin(id(0x20)));
        assert!(!pins.unpin(id(0xAA))); // never pinned → no-op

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
