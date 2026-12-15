// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Browsing contexts belonging to the runtime's single script agent.

use crate::OwnerResolvedCx as _;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use browsing_context_api::{
    ActiveDocument, BrowsingContextId, BrowsingContextTree, FrameAttributes, HistoryEntry,
    SandboxFlags, SessionHistory,
};
use genet_scripted_dom::html_encoding::{
    DocumentEncoding, HtmlDecodeOptions, decode_html_document,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::{
    CallCx, HostData, MAIN_REALM, NativeFn, RealmError, RealmId, ScriptEngine,
};

use crate::{HostState, SharedHost, Surface, SurfaceError};

#[derive(Default)]
pub(crate) struct FrameState {
    pub(crate) tree: Option<BrowsingContextTree>,
    /// Window realms used without a browsing-context tree still use the same
    /// session-history owner. The top realm's list moves into the tree when a
    /// frame, message or navigation first requires one.
    bare_histories: BTreeMap<RealmId, SessionHistory>,
    /// The realm the **top-level browsing context** is showing right now.
    ///
    /// Distinct from [`MAIN_REALM`], which is the agent's bootstrap realm: the
    /// one the engine refuses to discard, the one that owns the timer queue and
    /// the navigation drive, and the one whose global every `engine.eval`
    /// resolves against. The top-level document's realm is an ordinary realm
    /// from the realm API, created like a child's and replaced like a child's
    /// on navigation, and *this* is the field every top-document question
    /// resolves through. Zero until the top context is bound, which is also
    /// `MAIN_REALM` - the fallback a single-realm backend keeps for good.
    top_realm: RealmId,
    contexts: BTreeMap<RealmId, BrowsingContextId>,
    /// Retained Location objects must observe removal synchronously, before
    /// the queued destruction removes the realm's host and execution registration.
    detached_documents: std::collections::BTreeSet<RealmId>,
    records: BTreeMap<RealmId, FrameRecord>,
    /// Parent/owner relations remain readable by a parser script already
    /// running in a detached document until its queued destruction task runs.
    /// These entries are excluded from content-navigable enumeration and load
    /// barriers, which use `records` only.
    detached_relations: BTreeMap<RealmId, FrameRecord>,
    /// Contexts detached from the tree but not yet destroyed. HTML's "destroy a
    /// child navigable" splits here: the container stops having a content
    /// navigable synchronously, then the context is released in a later task.
    pending_teardown: Vec<Vec<(RealmId, Option<BrowsingContextId>)>>,
    pending_main_load: bool,
    /// The source a top-level navigation fetched, waiting for the task that
    /// parses it into the realm just opened for it, and whether that document
    /// runs scripts. A child's equivalent lives in its [`FrameRecord`]; the
    /// top-level context has none, so it lives here.
    pending_top_load: Option<(String, bool)>,
    /// The browsing-context key each live realm answers for, and the realm each
    /// key currently resolves to. A context's key never changes; the realm
    /// behind it does, every time the context navigates. This pair is the
    /// `WindowProxy`'s `[[Window]]` slot, kept host-side so that the proxy
    /// object itself holds nothing but the key.
    context_keys: BTreeMap<RealmId, ContextKey>,
    context_realms: BTreeMap<ContextKey, RealmId>,
    /// Each browsing context's `WindowProxy`, as the control function its
    /// bootstrap returned. Held here, rooted by the host, rather than named
    /// through the realm it was built in: that realm is discarded on the
    /// context's first navigation out of it, and the proxy has to outlive it.
    ///
    /// The proxy object itself is built natively by the engine adapter, before
    /// a line of script runs in that realm, and is one object in one heap -
    /// which is what makes `frame.contentWindow === childScript.window` hold
    /// across realms. A navigation replaces `context_realms`, and a discarded
    /// context loses its entry there, but a proxy a parent is still holding has
    /// to keep answering, so this entry outlives both.
    window_proxies: BTreeMap<ContextKey, HostData>,
    /// Navigations asked for but not yet performed. HTML's "navigate" is a
    /// task, not a synchronous call, and it has to be: `location.href = ...`
    /// runs *in* the realm the navigation is about to discard, and a realm
    /// cannot free the frame it is running in.
    pending_navigations: Vec<PendingNavigation>,
    /// The origin each realm's document had when it was bound, kept after the
    /// browsing context is gone. A discarded context still has to answer a
    /// parent that is holding its `WindowProxy` - HTML says its `document`
    /// keeps answering and only `closed` changes - and the tree it would be
    /// compared through no longer holds it. Never removed: a realm id is never
    /// reused, and this is the only record that a destroyed context was once
    /// same-origin with its holder.
    last_origins: BTreeMap<RealmId, String>,
    // Document-creation snapshots. None entries are masked opaque origins;
    // keeping real origins typed preserves opaque-origin identity comparisons.
    ancestor_origins: BTreeMap<RealmId, Vec<Option<browsing_context_api::Origin>>>,
}

/// One queued navigation. `target` is the realm the context is showing now -
/// resolved rather than the context key, so a navigation whose context has
/// meanwhile been destroyed is discovered and dropped.
pub(crate) struct PendingNavigation {
    target: RealmId,
    request: crate::FetchRequest,
    replace: bool,
    history_traversal: Option<HistoryTraversal>,
    referrer_policy: String,
    about_base_url: Option<String>,
    source_form: Option<(RealmId, NodeId)>,
    frame_source: bool,
}

/// A document-changing traversal names one entry in one exact history state.
/// Selection is deferred until the response has been accepted.
pub(crate) struct HistoryTraversal {
    source_index: usize,
    target_index: usize,
    generation: u64,
    target_url: String,
    target_document: u64,
}

impl HistoryTraversal {
    pub(crate) fn new(history: &SessionHistory, target_index: usize) -> Self {
        let entry = &history.entries()[target_index];
        Self {
            source_index: history.index(),
            target_index,
            generation: history.generation(),
            target_url: entry.url.clone(),
            target_document: entry.document,
        }
    }

    fn matches(&self, history: &SessionHistory) -> bool {
        history.index() == self.source_index
            && history.generation() == self.generation
            && history.entries().get(self.target_index).is_some_and(|entry| {
                entry.url == self.target_url && entry.document == self.target_document
            })
    }
}

/// A browsing context's stable identity for `WindowProxy` purposes: the id of
/// the first realm the context ever had. Distinct from [`BrowsingContextId`],
/// which the tree owns and which a realm cannot name from JS.
pub(crate) type ContextKey = RealmId;

struct FrameRecord {
    parent: RealmId,
    owner: NodeId,
    source: Option<String>,
    scripts: bool,
    lazy: bool,
    load_started: bool,
    parsed: bool,
    loaded: bool,
}

impl HostState {
    /// The live child document's effective resource base for this iframe.
    /// The child host owns its URL, inherited about-document base, and first
    /// connected `<base>` element; callers must not reconstruct those facts
    /// from the container's `src` attribute.
    pub fn child_document_base_url(&self, container: NodeId) -> Option<String> {
        let agent = self.agent.upgrade()?;
        let child = {
            let agent = agent.borrow();
            let realm = agent.frames.records.iter().find_map(|(realm, record)| {
                if record.owner != container {
                    return None;
                }
                let parent = agent.hosts.get(&record.parent)?;
                (parent.borrow().dom.arena_id() == self.dom.arena_id()).then_some(*realm)
            })?;
            agent.hosts.get(&realm)?.clone()
        };
        let base = child.borrow().document_base_url();
        base
    }
}

impl FrameState {
    pub(crate) fn ancestor_origins(&self, realm: RealmId) -> Option<Vec<String>> {
        if self.document_is_detached(realm) {
            return None;
        }
        Some(
            self.ancestor_origins
                .get(&realm)
                .into_iter()
                .flatten()
                .map(|origin| {
                    origin
                        .as_ref()
                        .map_or_else(|| "null".into(), |origin| origin.serialize())
                })
                .collect(),
        )
    }

    fn snapshot_ancestor_origins(&mut self, realm: RealmId, parent: RealmId, policy: &str) {
        let origin = |realm| {
            self.contexts
                .get(&realm)
                .and_then(|context| self.tree.as_ref()?.get(*context))
                .map(|context| context.document().origin.clone())
        };
        let (Some(parent_origin), Some(child_origin)) = (origin(parent), origin(realm)) else {
            return;
        };
        let mut masked = policy.eq_ignore_ascii_case("no-referrer")
            || (policy.eq_ignore_ascii_case("same-origin")
                && !parent_origin.is_same_origin(&child_origin));
        let mut list = vec![if masked {
            None
        } else {
            Some(parent_origin.clone())
        }];
        for ancestor in self.ancestor_origins.get(&parent).into_iter().flatten() {
            if masked
                && ancestor
                    .as_ref()
                    .is_some_and(|origin| origin.is_same_origin(&parent_origin))
            {
                list.push(None);
            } else {
                list.push(ancestor.clone());
                masked = false;
            }
        }
        self.ancestor_origins.insert(realm, list);
    }

    pub(crate) fn autofocus_allowed(&self, realm: RealmId) -> bool {
        self.document_is_active(realm)
            && self.same_origin(realm, self.top_realm())
            && self.contexts.get(&realm)
                .and_then(|id| self.tree.as_ref()?.get(*id))
                .is_none_or(|context| !context.sandbox().contains(SandboxFlags::AUTOMATIC_FEATURES))
    }

    pub(crate) fn form_submission_allowed(&self, realm: RealmId) -> bool {
        if !self.document_is_active(realm) {
            return false;
        }
        self.contexts.get(&realm)
            .and_then(|id| self.tree.as_ref()?.get(*id))
            .is_none_or(|context| !context.sandbox().contains(SandboxFlags::FORMS))
    }

    pub(crate) fn document_is_active(&self, realm: RealmId) -> bool {
        !self.document_is_detached(realm)
            && (realm == self.top_realm() || self.records.contains_key(&realm))
    }

    pub(crate) fn document_is_detached(&self, realm: RealmId) -> bool {
        self.detached_documents.contains(&realm)
    }

    /// The one accessor every top-document question goes through. See the
    /// field's note for why this is not [`MAIN_REALM`].
    pub(crate) fn top_realm(&self) -> RealmId {
        self.top_realm
    }

    /// Point the top-level browsing context at `realm`. Called once when the
    /// top document's realm is opened and again on every top-level navigation.
    pub(crate) fn set_top_realm(&mut self, realm: RealmId) {
        self.top_realm = realm;
    }

    pub(crate) fn defer_main_load(&mut self) -> bool {
        let top = self.top_realm;
        self.pending_main_load = self
            .records
            .values()
            .any(|record| record.parent == top && !record.lazy && !record.loaded);
        self.pending_main_load
    }

    fn initialize(&mut self, url: &str) {
        if self.tree.is_none() {
            let mut tree = BrowsingContextTree::new(url);
            if let Some(mut history) = self.bare_histories.remove(&self.top_realm) {
                // The embedding host may have changed the visible document URL
                // since the last bare-history operation. Match the current
                // entry to that URL before the tree takes ownership; its
                // document and origin are already initialized from `url`.
                history.current_mut().url = url.to_owned();
                let top = tree.top();
                *tree.get_mut(top).expect("top context").history_mut() = history;
            }
            self.contexts.insert(self.top_realm, tree.top());
            self.tree = Some(tree);
        }
    }

    pub(crate) fn same_origin(&self, from: RealmId, to: RealmId) -> bool {
        if from == to {
            return true;
        }
        match (
            self.tree.as_ref(),
            self.contexts.get(&from),
            self.contexts.get(&to),
        ) {
            (Some(tree), Some(from), Some(to)) => tree.is_same_origin(*from, *to),
            // One of them is a destroyed context whose `WindowProxy` somebody
            // is still holding. The tree cannot answer for that one any more,
            // so the origin it had when it was bound does; an opaque origin is
            // still never same-origin with anything, itself included.
            _ => {
                let from = self.origin(from);
                from == self.origin(to) && from != "null"
            },
        }
    }

    /// The realm holding `owner`'s nested browsing context, wherever that
    /// context's parent is. Owner ids are agent-wide identities, so this does
    /// not assume the removing script runs in the frame's parent realm -
    /// relocating a live iframe across arenas is exactly the case where it
    /// does not.
    fn realm_for_owner(&self, owner: NodeId) -> Option<RealmId> {
        self.records
            .iter()
            .find_map(|(&realm, record)| (record.owner == owner).then_some(realm))
    }

    fn relation_record(&self, realm: RealmId) -> Option<&FrameRecord> {
        self.records
            .get(&realm)
            .or_else(|| self.detached_relations.get(&realm))
    }

    /// Capture the parent chain while it is still connected. A load listener
    /// can detach any ancestor, so rebuilding this chain after dispatch would
    /// skip the removed intermediate contexts and strand a surviving barrier.
    fn ancestor_chain(&self, realm: RealmId) -> Vec<RealmId> {
        let top = self.top_realm();
        let mut chain = Vec::new();
        let mut current = realm;
        while current != top && !chain.contains(&current) {
            chain.push(current);
            let Some(parent) = self.relation_record(current).map(|record| record.parent) else {
                break;
            };
            current = parent;
        }
        if !chain.contains(&top) {
            chain.push(top);
        }
        chain
    }

    /// Whether `owner` still embeds a live nested browsing context.
    pub(crate) fn holds_context(&self, owner: NodeId) -> bool {
        self.realm_for_owner(owner).is_some()
    }

    /// `root` and every realm nested beneath it, ancestor before descendant;
    /// state is released in the reverse order.
    fn realm_tree(&self, root: RealmId) -> Vec<RealmId> {
        let mut order = vec![root];
        let mut index = 0;
        while index < order.len() {
            let parent = order[index];
            for (&realm, record) in &self.records {
                if record.parent == parent && !order.contains(&realm) {
                    order.push(realm);
                }
            }
            index += 1;
        }
        order
    }

    /// The synchronous half of destroying a child navigable: `root` and every
    /// realm beneath it stop being anyone's content navigable. `contentWindow`,
    /// `window.length` and the adoption preflight all answer from these maps, so
    /// after this the element is context-free even though its document has not
    /// been destroyed yet. Returns whether anything was queued.
    fn detach_subtree(&mut self, root: RealmId) -> bool {
        let group = self.realm_tree(root);
        if group.is_empty() || !self.records.contains_key(&root) {
            return false;
        }
        let detached = group
            .into_iter()
            .map(|realm| {
                if let Some(record) = self.records.remove(&realm) {
                    self.detached_relations.insert(realm, record);
                }
                self.ancestor_origins.remove(&realm);
                self.detached_documents.insert(realm);
                (realm, self.contexts.remove(&realm))
            })
            .collect();
        self.pending_teardown.push(detached);
        true
    }

    /// Bind `realm` to `key`, making it the context's current `Window`. Called
    /// once per realm: with its own id when the context is created, and with the
    /// context's existing key when a navigation replaces its realm.
    pub(crate) fn bind_context(&mut self, realm: RealmId, key: ContextKey) {
        self.context_keys.insert(realm, key);
        self.context_realms.insert(key, realm);
        let origin = self.origin(realm);
        self.last_origins.insert(realm, origin);
    }

    /// The key of the context `realm` currently serves, allocating `realm`'s own
    /// id as a fresh key when it serves none yet. Total, so a realm created
    /// outside the frame surface still gets a `WindowProxy`.
    fn context_key(&mut self, realm: RealmId) -> ContextKey {
        if let Some(&key) = self.context_keys.get(&realm) {
            return key;
        }
        self.bind_context(realm, realm);
        realm
    }

    /// Record the control function of the `WindowProxy` built for context
    /// `key`. Called once per context, when its first realm is created.
    pub(crate) fn set_window_proxy(&mut self, key: ContextKey, control: HostData) {
        self.window_proxies.insert(key, control);
    }

    /// Drop a destroyed context's host-side hold on its `WindowProxy` control.
    /// The control is bound to the context's last global, so the hold would
    /// keep that realm, and every node its document reflected, alive for the
    /// agent's life. A parent still holding the proxy keeps it alive itself.
    fn drop_window_proxy(&mut self, realm: RealmId) {
        if let Some(&key) = self.context_keys.get(&realm) {
            if self.context_realms.get(&key) == Some(&realm) {
                self.window_proxies.remove(&key);
            }
        }
    }

    /// The context's `WindowProxy` control function, or `None` if the context
    /// never got one - a backend without the global-`this` entry, or a realm
    /// created outside the frame surface.
    fn window_proxy_control(&self, key: ContextKey) -> Option<HostData> {
        self.window_proxies.get(&key).cloned()
    }

    /// Release a realm's binding. The key outlives it only if something else has
    /// already claimed it, which is what a navigation does before the old realm
    /// is torn down.
    fn release_context(&mut self, realm: RealmId) {
        self.bare_histories.remove(&realm);
        if let Some(key) = self.context_keys.remove(&realm) {
            if self.context_realms.get(&key) == Some(&realm) {
                self.context_realms.remove(&key);
            }
        }
    }

    /// The origin of the document `realm` is showing. Falls back to the origin
    /// it was bound with once its browsing context is gone - a destroyed
    /// context still answers a parent that holds its `WindowProxy`, and there
    /// is nothing left in the tree to compare through.
    fn origin(&self, realm: RealmId) -> String {
        self.environment_origin(realm)
            .unwrap_or_else(|| "null".into())
    }

    pub(crate) fn environment_origin(&self, realm: RealmId) -> Option<String> {
        // The host sets the initial top URL before the lazy context tree is
        // created. Its provisional binding has no environment origin yet.
        if self.tree.is_none() && !self.document_is_detached(realm) {
            return None;
        }
        self.contexts
            .get(&realm)
            .and_then(|id| self.tree.as_ref()?.get(*id))
            .map(|context| context.document().origin.serialize())
            .or_else(|| self.last_origins.get(&realm).cloned())
    }

    /// The browsing context showing `realm`'s document.
    pub(crate) fn context_of(&self, realm: RealmId) -> Option<BrowsingContextId> {
        self.contexts.get(&realm).copied()
    }
}

fn host<E: ScriptEngine>(cx: &E::CallCx<'_>) -> Option<SharedHost> {
    cx.host_data()?.downcast::<RefCell<HostState>>().ok()
}

fn failure<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    error: impl std::fmt::Display,
) -> Result<E::Value, E::Error> {
    Err(cx.error(&error.to_string()))
}

fn security_error<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
    cx.make_string("__security_error__")
}

fn eval<E: ScriptEngine>(cx: &mut E::CallCx<'_>, source: &str) -> Result<E::Value, E::Error> {
    E::eval_from_call(cx, source).map_err(|error| cx.error(&error.to_string()))
}

fn realm_eval<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    source: &str,
) -> Result<E::Value, E::Error> {
    E::eval_in_realm_from_call(cx, realm, source)
}

/// Complete a document whose load the last image request was delaying: its
/// frames, if any are still loading, complete it instead.
pub(crate) fn finish_document_load<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    host: &crate::SharedHost,
) -> Result<(), E::Error> {
    let Some(agent) = host.borrow().agent.upgrade() else {
        return Ok(());
    };
    let realm = cx.current_realm();
    {
        let mut a = agent.borrow_mut();
        if realm == a.frames.top_realm() && a.frames.defer_main_load() {
            return Ok(());
        }
    }
    host.borrow_mut().markup.ready_state = crate::ReadyState::Complete;
    dispatch_user_agent_event_in_realm::<E>(cx, realm, "document", "readystatechange", false)?;
    dispatch_user_agent_event_in_realm::<E>(cx, realm, "window", "load", false)
}

fn dispatch_user_agent_event_in_realm<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    target_expression: &str,
    event_type: &str,
    bubbles: bool,
) -> Result<(), E::Error> {
    let target = realm_eval::<E>(cx, realm, target_expression)?;
    crate::dom::adoption::dispatch_user_agent_event_from_call::<E>(
        cx, realm, target, event_type, bubbles,
    )
}

/// Queue load-walk continuation on the nearest context which survived the
/// reentrant callback. Destruction and this continuation share that context's
/// timer queue, preserving destruction-before-more-load-work ordering.
fn schedule_detached_frame_completion<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    ancestors: &[RealmId],
) -> Result<(), E::Error> {
    let top = agent.borrow().frames.top_realm();
    let completion_realm = {
        let a = agent.borrow();
        ancestors
            .iter()
            .copied()
            .find(|ancestor| *ancestor == top || a.frames.records.contains_key(ancestor))
            .unwrap_or(top)
    };
    realm_eval::<E>(
        cx,
        completion_realm,
        "setTimeout(function(){ __completeDetachedFrameLoad(); },0)",
    )?;
    Ok(())
}

fn view<E: ScriptEngine>(cx: &mut E::CallCx<'_>, target: RealmId) -> Result<E::Value, E::Error> {
    let viewer = cx.current_realm();
    view_from::<E>(cx, viewer, target)
}

fn view_from<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    viewer: RealmId,
    target: RealmId,
) -> Result<E::Value, E::Error> {
    let Some(host) = host::<E>(cx) else {
        return Ok(cx.make_null());
    };
    let Some(agent) = host.borrow().agent.upgrade() else {
        return Ok(cx.make_null());
    };
    // The browsing context's one WindowProxy, whoever is looking. There is no
    // second object for a cross-origin window: the proxy answers differently
    // per accessing realm, which is what keeps `contentWindow` one identity
    // across a navigation that changes the frame's origin. `viewer` is
    // therefore not a parameter of *which* object, only of what it will say.
    let _ = viewer;
    let key = agent.borrow_mut().frames.context_key(target);
    match window_proxy::<E>(cx, key) {
        Ok(value) => Ok(value),
        Err(error) => failure::<E>(cx, error),
    }
}

/// The control function of the `WindowProxy` built for context `key`.
fn proxy_control<E: ScriptEngine>(cx: &E::CallCx<'_>, key: ContextKey) -> Option<HostData> {
    let host = host::<E>(cx)?;
    let agent = host.borrow().agent.upgrade()?;
    let control = agent.borrow().frames.window_proxy_control(key);
    control
}

/// Invoke a context's `WindowProxy` control function. See `window_proxy.js` for
/// the operations.
fn proxy_control_call<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    key: ContextKey,
    operation: &str,
    arguments: Vec<E::Value>,
) -> Result<E::Value, RealmError> {
    let holder = proxy_control::<E>(cx, key)
        .ok_or(RealmError::Refused("the context has no window proxy"))?;
    let name = cx
        .make_string(operation)
        .map_err(|_| RealmError::Refused("could not name a window-proxy operation"))?;
    let this = cx.undefined();
    let mut args = vec![name];
    args.extend(arguments);
    let control = holder
        .downcast_ref::<E::Value>()
        .ok_or(RealmError::Refused(
            "the window proxy belongs to another engine",
        ))?;
    E::call_from_call(cx, control, &this, &args)
        .map_err(|_| RealmError::Refused("the window-proxy control threw"))
}

/// Point the `WindowProxy` of context `key` at `realm`'s global object. This is
/// the `[[Window]]` write: the runtime performs it once when the context is
/// created, and a navigation performs it again with the new document's global.
/// Nothing else moves the slot.
pub(crate) fn bind_window_proxy<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    key: ContextKey,
    realm: RealmId,
) -> Result<(), RealmError> {
    let global = E::realm_global_from_call(cx, realm)?;
    let name = cx
        .make_string(&realm.to_string())
        .map_err(|_| RealmError::Refused("could not name a realm"))?;
    proxy_control_call::<E>(cx, key, "bind", vec![global, name])?;
    Ok(())
}

/// [`bind_window_proxy`], from outside any callback: the `[[Window]]` write
/// that names `realm` and its global object to the context's `WindowProxy`.
pub(crate) fn bind_window_proxy_realm<E: ScriptEngine>(
    engine: &mut E,
    agent: &Rc<RefCell<crate::AgentState>>,
    realm: RealmId,
    key: ContextKey,
) -> Result<(), RealmError> {
    let holder = agent.borrow().frames.window_proxy_control(key);
    let Some(holder) = holder else {
        return Ok(());
    };
    let global = engine.realm_global(realm)?;
    let operation = engine.eval_in_realm(realm, "('bind')")?;
    let name = engine.eval_in_realm(realm, &format!("String({realm})"))?;
    let undefined = engine.eval_in_realm(realm, "undefined")?;
    let control = holder
        .downcast_ref::<E::Value>()
        .ok_or(RealmError::Refused(
            "the window proxy belongs to another engine",
        ))?;
    engine.call_function(control, &undefined, &[operation, global, name])?;
    Ok(())
}

/// [`bind_window_proxy_hooks_from_call`], from outside any callback.
pub(crate) fn bind_window_proxy_hooks_in_realm<E: ScriptEngine>(
    engine: &mut E,
    agent: &Rc<RefCell<crate::AgentState>>,
    realm: RealmId,
    key: ContextKey,
) -> Result<(), RealmError> {
    let holder = agent.borrow().frames.window_proxy_control(key);
    let Some(holder) = holder else {
        return Ok(());
    };
    let hook = engine.eval_in_realm(realm, "__windowProxyHost")?;
    // Parenthesised so it is an expression and not a directive prologue, which
    // would leave the script with an empty completion value.
    let operation = engine.eval_in_realm(realm, "('host')")?;
    let undefined = engine.eval_in_realm(realm, "undefined")?;
    let control = holder
        .downcast_ref::<E::Value>()
        .ok_or(RealmError::Refused(
            "the window proxy belongs to another engine",
        ))?;
    engine.call_function(control, &undefined, &[operation, hook])?;
    Ok(())
}

/// Hand the `WindowProxy` of context `key` the host hook of the realm `cx` is
/// in, now that the realm has a surface. The hook is the native the
/// cross-origin branch dispatches through, and it is replaced on every
/// navigation so that it never outlives the realm that owns it.
pub(crate) fn bind_window_proxy_hooks_from_call<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    key: ContextKey,
) -> Result<(), RealmError> {
    if proxy_control::<E>(cx, key).is_none() {
        return Ok(());
    }
    let hook = E::eval_from_call(cx, "__windowProxyHost")?;
    proxy_control_call::<E>(cx, key, "host", vec![hook])?;
    Ok(())
}

/// The `WindowProxy` for `key`. The object itself never changes and never goes
/// stale: a navigation repoints it, and a discarded context's proxy keeps the
/// `Window` it last held, which is what HTML says a parent still holding it
/// sees.
fn window_proxy<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    key: ContextKey,
) -> Result<E::Value, RealmError> {
    proxy_control_call::<E>(cx, key, "proxy", Vec::new())
}

fn invoke<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    function: &E::Value,
    args: &[E::Value],
) -> Result<E::Value, E::Error> {
    let this = cx.undefined();
    E::call_from_call(cx, function, &this, args)
}

fn post_message<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    source: RealmId,
    target: RealmId,
    offset: usize,
) -> Result<E::Value, E::Error> {
    let Some(h) = host::<E>(cx) else {
        return Ok(cx.undefined());
    };
    let Some(agent) = h.borrow().agent.upgrade() else {
        return Ok(cx.undefined());
    };
    let base = h
        .borrow()
        .base_url
        .clone()
        .unwrap_or_else(|| "about:blank".into());
    agent.borrow_mut().frames.initialize(&base);
    let normalize = realm_eval::<E>(cx, source, "__frameNormalize")?;
    let options = cx.arg(offset + 1);
    let origin_value = invoke::<E>(cx, &normalize, &[options])?;
    let requested = cx.value_to_string(&origin_value)?;
    let serialize = realm_eval::<E>(cx, source, "__frameSerialize")?;
    let payload = cx.arg(offset);
    let options = cx.arg(offset + 1);
    let transfer = cx.arg(offset + 2);
    let record = invoke::<E>(cx, &serialize, &[payload, options, transfer])?;
    let (source_origin, allowed) = {
        let a = agent.borrow();
        let source_origin = a.frames.origin(source);
        let allowed = requested == "*"
            || if requested == "/" {
                a.frames.same_origin(source, target)
            } else {
                requested != "null" && requested == a.frames.origin(target)
            };
        (source_origin, allowed)
    };
    if !allowed {
        return Ok(cx.undefined());
    }
    let sender = view_from::<E>(cx, target, source)?;
    let origin = cx.make_string(&source_origin)?;
    let deliver = realm_eval::<E>(cx, target, "__frameDeliver")?;
    invoke::<E>(cx, &deliver, &[record, sender, origin])?;
    Ok(cx.undefined())
}

struct PostMessage;
impl<E: ScriptEngine> NativeFn<E> for PostMessage {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let source = cx.caller_realm();
        let mut target = cx.current_realm();
        let compare = eval::<E>(cx, "__frameSameReceiver")?;
        let is_view = eval::<E>(cx, "__frameIsWindowView")?;
        let Some(h) = host::<E>(cx) else {
            return Ok(cx.undefined());
        };
        let Some(agent) = h.borrow().agent.upgrade() else {
            return Ok(cx.undefined());
        };
        let realms: Vec<_> = agent.borrow().hosts.keys().copied().collect();
        let mut valid = false;
        for realm in realms {
            let global = E::realm_global_from_call(cx, realm)
                .map_err(|error| cx.error(&error.to_string()))?;
            let receiver = cx.this_value();
            let matches = invoke::<E>(cx, &compare, &[receiver, global])?;
            let matches = cx.value_to_string(&matches)?;
            if matches == "undefined" {
                valid = true;
                break;
            }
            // `window.postMessage(...)` now calls through the context's
            // WindowProxy, so the receiver is legitimately either object.
            let key = {
                let mut a = agent.borrow_mut();
                a.frames.context_key(realm)
            };
            let view = window_proxy::<E>(cx, key).map_err(|e| cx.error(&e.to_string()))?;
            let global = E::realm_global_from_call(cx, realm)
                .map_err(|error| cx.error(&error.to_string()))?;
            let receiver = cx.this_value();
            let matches = invoke::<E>(cx, &is_view, &[receiver, global, view])?;
            if cx.value_to_string(&matches)? == "true" {
                target = realm;
                valid = true;
                break;
            }
        }
        if !valid {
            return Err(cx.error("postMessage receiver is not a Window"));
        }
        post_message::<E>(cx, source, target, 0)
    }
}
struct PostToWindow;
impl<E: ScriptEngine> NativeFn<E> for PostToWindow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = cx.arg(0);
        let target = cx
            .value_to_string(&id)?
            .parse::<RealmId>()
            .unwrap_or(MAIN_REALM);
        let source = cx.current_realm();
        post_message::<E>(cx, source, target, 1)
    }
}

impl<E: ScriptEngine> crate::Runtime<E> {
    /// Bind each child's host providers before any authored child script runs.
    pub fn set_child_host_initializer(
        &mut self,
        initializer: impl Fn(RealmId, &SharedHost) + 'static,
    ) {
        self.agent.borrow_mut().child_host_initializer = Some(Rc::new(initializer));
    }

    /// Whether a top-level navigation may proceed. HTML gives the user agent
    /// the last word on where the top-level browsing context goes; a host that
    /// shows chrome wants to arbitrate, and a plain scripted runtime does not
    /// (the default is to allow). A child navigation is never asked: a document
    /// navigating its own nested contexts is the page's business.
    pub fn set_top_level_navigation_policy(&mut self, policy: impl Fn(&str) -> bool + 'static) {
        self.agent.borrow_mut().top_level_navigation_policy = Some(Rc::new(policy));
    }
    /// Live child document realms keyed by the embedding element's opaque id.
    pub fn frame_realms(&self, parent: RealmId) -> Vec<(u64, RealmId)> {
        self.agent
            .borrow()
            .frames
            .records
            .iter()
            .filter(|(_, record)| record.parent == parent)
            .map(|(&realm, record)| (record.owner.raw() as u64, realm))
            .collect()
    }
}

/// The deferred half of HTML's "destroy a child navigable": finish destroying
/// each already detached document and release its runtime state. Iframe removal does not
/// fire `pagehide` or `unload`; state is released child-first so a parent's
/// registrations outlive its children's.
///
/// Every step is best-effort past the first: a realm whose global already threw
/// must not leave its siblings half-torn-down, and this runs from a task with
/// nobody left to report a failure to.
fn run_pending_teardown<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
) -> Result<(), E::Error> {
    let cancel = agent.borrow().cancel_realm_tasks.clone();
    loop {
        let Some(group) = agent.borrow_mut().frames.pending_teardown.pop() else {
            return Ok(());
        };
        let retiring: Vec<_> = group.iter().map(|(realm, _)| *realm).collect();
        // Script can still hold the removed documents' nodes; their stores
        // outlive their realms under a surviving custody realm.
        let custody = crate::dom::adoption::preserve_reflectors::<E>(cx, agent, &retiring, true)?;
        for (realm, context) in group.iter().rev() {
            agent.borrow_mut().frames.detached_relations.remove(realm);
            // A parent may still hold this global. Leave it reporting what HTML
            // says a discarded context reports, before the realm goes.
            let _ = realm_eval::<E>(cx, *realm, "__discardBrowsingContext()");
            if let Some(cancel) = cancel
                .as_ref()
                .and_then(|value| value.downcast_ref::<E::Value>())
            {
                let id = cx.make_string(&realm.to_string())?;
                let _ = invoke::<E>(cx, cancel, &[id]);
            }
            crate::webrtc::discard_from_call::<E>(cx, agent, *realm);
            {
                let mut a = agent.borrow_mut();
                a.frames.drop_window_proxy(*realm);
                a.frames.release_context(*realm);
                a.dom_adoption.remove_realm(*realm);
                crate::dom::retained::retire(&mut a, *realm, &custody);
                a.task_hooks.retain(|(owner, _), _| owner != realm);
                a.opaque_roots.remove(realm);
                a.fetch_realms.retain(|_, owner| owner != realm);
            }
            if let Some(context) = *context {
                if let Some(tree) = agent.borrow_mut().frames.tree.as_mut() {
                    tree.discard(context);
                }
            }
            let _ = E::discard_realm_from_call(cx, *realm);
        }
    }
}

/// The removal half of the frame surface: the bootstrap's mutation funnel hands
/// each iframe leaving a connected tree to this, before the tree moves. The
/// context is detached here and destroyed in the queued task. HTML's iframe
/// removing steps sever the nested navigable without firing unload events.
struct DiscardFrame;
impl<E: ScriptEngine> NativeFn<E> for DiscardFrame {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return Ok(cx.undefined());
        };
        let owner = node.id();
        let container = node.owner_realm();
        drop(node);
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        let realm = agent.borrow().frames.realm_for_owner(owner);
        let Some(realm) = realm else {
            return Ok(cx.undefined());
        };
        if !agent.borrow_mut().frames.detach_subtree(realm) {
            return Ok(cx.undefined());
        }
        // Queued on the container's realm, which by construction survives the
        // subtree being destroyed - the same route the initial load takes.
        realm_eval::<E>(
            cx,
            container,
            "setTimeout(function(){ __runFrameTeardown(); },0)",
        )?;
        Ok(cx.undefined())
    }
}

/// Drains whatever `__discardFrame` detached. Installed in every realm because
/// any realm can be the one that removed a frame.
struct RunFrameTeardown;
impl<E: ScriptEngine> NativeFn<E> for RunFrameTeardown {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        run_pending_teardown::<E>(cx, &agent)?;
        Ok(cx.undefined())
    }
}

/// How many nested browsing contexts this agent currently holds. The funnel
/// asks before walking a removed subtree, so a document with no frames pays one
/// integer read per removal instead of a `querySelectorAll`.
struct LiveFrameCount;
impl<E: ScriptEngine> NativeFn<E> for LiveFrameCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let count = host::<E>(cx)
            .and_then(|h| h.borrow().agent.upgrade())
            .map(|agent| agent.borrow().frames.records.len())
            .unwrap_or(0);
        eval::<E>(cx, &count.to_string())
    }
}

/// Make the `WindowProxy` of the context keyed `key` the global `this` of the
/// realm `cx` is in, before a line of script has run there.
///
/// A context meeting its first document has no proxy yet, and gets one built
/// over a fresh shadow object with the handler that carries the WindowProxy
/// semantics already installed - so the host surface installed next lands on
/// the global object behind the proxy, not on the shadow. A navigation reuses
/// the proxy the context already has, which is the whole point of the object,
/// and only performs the `[[Window]]` write.
///
/// A backend that cannot take a global `this` is a no-op: one browsing context,
/// no navigation, and every identity test still holds against the global.
pub(crate) fn install_window_proxy_from_call<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    key: ContextKey,
) -> Result<(), RealmError> {
    let realm = cx.current_realm();
    let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return Err(RealmError::Refused("the realm has left its agent"));
    };
    if proxy_control::<E>(cx, key).is_none() {
        let proxy = match E::new_window_proxy_from_call(cx) {
            Ok(proxy) => proxy,
            Err(RealmError::Unsupported) => return Ok(()),
            Err(error) => return Err(error),
        };
        let global = E::realm_global_from_call(cx, realm)?;
        E::set_global_from_call(cx, crate::WINDOW_PROXY_GLOBAL_SLOT, &global)?;
        E::finish_global_this_from_call(cx, &proxy)?;
        let control = E::eval_from_call(cx, crate::WINDOW_PROXY_BOOTSTRAP)?;
        agent
            .borrow_mut()
            .frames
            .set_window_proxy(key, Rc::new(control));
        // The bootstrap knows the Window it ran in but not that Window's realm
        // id, and the cross-origin branch compares realms. One idempotent
        // `[[Window]]` write supplies it.
        bind_window_proxy::<E>(cx, key, realm)?;
        return Ok(());
    }
    let global = E::realm_global_from_call(cx, realm)?;
    E::set_global_from_call(cx, crate::WINDOW_PROXY_GLOBAL_SLOT, &global)?;
    bind_window_proxy::<E>(cx, key, realm)?;
    let proxy = window_proxy::<E>(cx, key)?;
    E::finish_global_this_from_call(cx, &proxy)
}

fn iframe_attribute<'a>(host: &'a HostState, owner: NodeId, name: &str) -> Option<&'a str> {
    host.dom.attribute(
        owner,
        &layout_dom_api::Namespace::from(""),
        &layout_dom_api::LocalName::from(name),
    )
}

fn iframe_referrer_policy(agent: &crate::AgentState, parent: RealmId, owner: NodeId) -> String {
    agent
        .hosts
        .get(&parent)
        .and_then(|host| iframe_attribute(&host.borrow(), owner, "referrerpolicy").map(str::to_owned))
        .unwrap_or_default()
}

fn iframe_navigation_request(
    host: &HostState,
    url: &str,
    referrer_policy: &str,
) -> crate::FetchRequest {
    let policy = crate::policy::document_policy(host);
    let mut request = navigation_get(url);
    request.referrer = host.base_url.clone().unwrap_or_default();
    request.referrer_policy = crate::policy::parse_attribute(referrer_policy)
        .map(str::to_owned)
        .unwrap_or(policy.referrer_policy);
    request.upgrade_insecure_requests = policy.upgrade_insecure_requests;
    request.block_all_mixed_content = policy.block_all_mixed_content;
    request
}

struct FrameWindow;
impl<E: ScriptEngine> NativeFn<E> for FrameWindow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(raw) = cx.owned_node(&value)? else {
            return Ok(cx.make_null());
        };
        let node = raw.id();
        // The frame's parent is its *container document's* realm, which is the
        // realm that physically owns the element - not the realm whose script
        // happened to read `contentWindow`, and not the realm its reflector was
        // minted in. Relocating a live iframe across arenas separates all three.
        let parent = raw.owner_realm();
        let parent_host = raw.host().clone();
        let Some(agent) = parent_host.borrow().agent.upgrade() else {
            return Ok(cx.make_null());
        };
        if !parent_host.borrow().dom.is_live(node) {
            return Err(cx.error("frame access requires its owning document realm"));
        }
        if !parent_host.borrow_mut().is_connected_node(node) {
            return Ok(cx.make_null());
        }
        let existing = agent
            .borrow()
            .frames
            .records
            .iter()
            .find_map(|(&realm, record)| {
                (record.parent == parent && record.owner == node).then_some(realm)
            });
        if let Some(realm) = existing {
            return view::<E>(cx, realm);
        }
        let (
            attrs,
            source,
            mut url,
            base,
            fetch,
            loader,
            websocket,
            webrtc_factory,
            wake,
            resource_wake,
            decode_options,
        ) = {
            let mut h = parent_host.borrow_mut();
            if !h.is_connected_node(node) {
                return Ok(cx.make_null());
            }
            let attr = |name: &str| {
                h.dom
                    .attribute(
                        node,
                        &layout_dom_api::Namespace::from(""),
                        &layout_dom_api::LocalName::from(name),
                    )
                    .map(str::to_owned)
            };
            let attrs = FrameAttributes {
                name: attr("name"),
                sandbox: attr("sandbox"),
                allow: attr("allow"),
                loading: attr("loading"),
            };
            let srcdoc = attr("srcdoc");
            let src = attr("src").unwrap_or_default();
            let base = h
                .document_base_url()
                .unwrap_or_else(|| "about:blank".to_owned());
            let url = if srcdoc.is_some() {
                "about:srcdoc".into()
            } else if src.is_empty() {
                "about:blank".into()
            } else {
                crate::fetch::resolve_against(Some(&base), &src)
            };
            (
                attrs,
                srcdoc,
                url,
                base,
                h.fetch.clone(),
                h.script_loader.clone(),
                h.websocket.clone(),
                h.webrtc_factory.clone(),
                h.worker_wake.clone(),
                h.worker_resource_wake.clone(),
                h.dom.html_decode_options(),
            )
        };
        // Match the existing host frame-loader policy: lazy frames retain an
        // initial context but have no loading task until a host activates them.
        let lazy = attrs
            .loading
            .as_deref()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));
        // Initial about:blank bypasses navigation and lazy loading. Query and
        // fragment components do not change whether this URL matches blank.
        let initial_blank = source.is_none()
            && url::Url::parse(&url)
                .is_ok_and(|url| url.scheme() == "about" && url.path() == "blank");
        let lazy = lazy && !initial_blank;
        let referrer_policy = iframe_referrer_policy(&agent.borrow(), parent, node);
        let top_parent = agent.borrow().frames.top_realm() == parent;
        let mut encoding = DocumentEncoding::default();
        let mut response_headers = Vec::new();
        let source = if source.is_some() || lazy {
            source
        } else if initial_blank {
            Some(String::new())
        } else if let Some(response) = fetch
            .as_ref()
            .filter(|_| top_parent)
            .and_then(|handler| {
                let request =
                    iframe_navigation_request(&parent_host.borrow(), &url, &referrer_policy);
                handler.fetch_iframe(request)
            })
            .or_else(|| loader.as_ref().and_then(|loader| loader.load_document(&url)))
        {
            if response.network_error
                || matches!(response.status, 204 | 205)
                || matches!(
                    response.response_type.as_str(),
                    "opaque" | "opaqueredirect" | "error"
                )
            {
                None
            } else {
                if !response.url.is_empty() {
                    url = response.url;
                }
                let mut options = decode_options;
                options.same_origin_parent_encoding = eligible_parent_encoding(
                    &agent,
                    parent,
                    &url,
                    attrs.sandbox.as_deref().is_some_and(|s| {
                        !s.split_ascii_whitespace()
                            .any(|t| t.eq_ignore_ascii_case("allow-same-origin"))
                    }),
                );
                let decoded = decode_html_document(
                    &response.body,
                    response
                        .headers
                        .iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
                        .map(|(_, v)| v.as_str()),
                    options,
                );
                encoding = decoded.encoding;
                response_headers = response.headers;
                Some(decoded.source)
            }
        } else {
            loader.as_ref().and_then(|loader| loader.load(&url))
        };
        let Some((context, scripts)) = ({
            let mut a = agent.borrow_mut();
            let document_url = a
                .hosts
                .get(&a.frames.top_realm())
                .and_then(|host| host.borrow().base_url.clone())
                .unwrap_or_else(|| "about:blank".to_owned());
            a.frames.initialize(&document_url);
            // HTML creates a child navigable only when the container's *node
            // document* has a navigable of its own. It may not: appending an
            // `iframe` into the document of its own child destroys that child's
            // browsing context by the removing steps, and the element's
            // container document is then one whose navigable is gone. Such a
            // container has no content navigable at all - `contentWindow` is
            // null - rather than a fresh one parented in nothing.
            let Some(&parent_context) = a.frames.contexts.get(&parent) else {
                return Ok(cx.make_null());
            };
            let tree = a.frames.tree.as_mut().expect("initialized");
            let context = tree
                .create_child(parent_context, raw.raw(), &attrs)
                .expect("live parent");
            let flags = tree.get(context).expect("new child").sandbox();
            let origin = if flags.contains(SandboxFlags::ORIGIN) {
                tree.get(context)
                    .expect("new child")
                    .document()
                    .origin
                    .clone()
            } else if lazy || initial_blank || url == "about:srcdoc" {
                tree.get(parent_context)
                    .expect("parent")
                    .document()
                    .origin
                    .clone()
            } else {
                tree.mint_origin(&url)
            };
            tree.get_mut(context)
                .expect("new child")
                .navigate(ActiveDocument {
                    url: if lazy {
                        "about:blank".into()
                    } else {
                        url.clone()
                    },
                    origin,
                    initial_about_blank: lazy || initial_blank,
                });
            Some((context, !flags.contains(SandboxFlags::SCRIPTS)))
        }) else {
            return Ok(cx.make_null());
        };
        let style = parent_host.borrow().computed_style.clone();
        let dimension = |name: &str, fallback: f32| {
            style
                .as_ref()
                .and_then(|handler| handler.computed_value(raw.raw(), name))
                .and_then(|value| {
                    value
                        .trim()
                        .strip_suffix("px")
                        .and_then(|value| value.parse::<f32>().ok())
                })
                .filter(|value| value.is_finite() && *value >= 0.0)
                .unwrap_or(fallback)
        };
        let viewport_size = (dimension("width", 300.0), dimension("height", 150.0));
        drop(raw);
        let plan = DocumentPlan {
            encoding,
            decode_options,
            container: Some((parent, node)),
            reuse_host: None,
            context,
            key: None,
            about_base_url: (lazy || url == "about:srcdoc" || initial_blank).then_some(base),
            document_url: if lazy {
                "about:blank".into()
            } else {
                url.clone()
            },
            source,
            scripts,
            lazy,
            initial_blank,
            referrer_policy,
            response_headers,
            viewport_size,
            seams: HostSeams {
                fetch,
                script_loader: loader,
                websocket,
                webrtc_factory,
                worker_wake: wake,
                worker_resource_wake: resource_wake,
                secure_context: parent_host.borrow().secure_context,
            },
        };
        match open_document_realm::<E>(cx, &agent, plan) {
            Ok(realm) => {
                if initial_blank {
                    // Finish realm creation and proxy binding before authored
                    // callbacks can remove or navigate this context. This
                    // event belongs to the iframe, not the child Window.
                    let hook = agent
                        .borrow()
                        .task_hooks
                        .get(&(parent, "__dispatchFrameLoad"))
                        .cloned()
                        .ok_or_else(|| cx.error("frame load hook is unavailable"))?;
                    let hook = hook
                        .downcast_ref::<E::Value>()
                        .ok_or_else(|| cx.error("frame load hook belongs to another engine"))?;
                    let raw = cx.make_string(&node.raw().to_string())?;
                    invoke::<E>(cx, hook, &[raw])?;
                }
                view::<E>(cx, realm)
            },
            Err(error) => {
                if let Some(tree) = agent.borrow_mut().frames.tree.as_mut() {
                    tree.discard(context);
                }
                failure::<E>(cx, error)
            },
        }
    }
}

/// The seams a new document realm inherits from whichever document set it
/// loading: its fetch route, script loader, websocket handler and the two
/// worker wakeups. All refcounted handles, so this is a cheap clone of the
/// navigating document's host.
struct HostSeams {
    fetch: Option<Rc<dyn crate::fetch::FetchHandler>>,
    script_loader: Option<Rc<dyn crate::ScriptResourceLoader>>,
    websocket: Option<Rc<dyn crate::WebSocketHandler>>,
    webrtc_factory: Option<Rc<dyn crate::WebRtcFactory>>,
    worker_wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    worker_resource_wake: Option<std::sync::Arc<dyn Fn(String) + Send + Sync>>,
    /// The creating document's secure context, which an `about:` or `data:`
    /// document inherits.
    secure_context: crate::secure_context::SecureContext,
}

/// Everything needed to put a document in a browsing context, whether it is the
/// context's first document or its fifth. A navigation supplies the context's
/// existing `key`; it is never `lazy` or an `initial_blank` completion.
struct DocumentPlan {
    encoding: DocumentEncoding,
    decode_options: HtmlDecodeOptions,
    /// The container element's realm and node, or `None` for the **top-level**
    /// browsing context, which has neither. A context with a container gets a
    /// [`FrameRecord`] and loads through `__loadFrameDocument`; the top-level
    /// one carries no record - its absence is what `navigate` reads to tell a
    /// top-level context from a child - and loads through `__loadTopDocument`.
    container: Option<(RealmId, NodeId)>,
    /// The `HostState` cell to write the new document's state into, rather than
    /// allocating a fresh one. Only the top-level context supplies this, and it
    /// is what lets `Runtime::host()` keep returning a borrow of a field across
    /// a navigation that replaces everything the field points at.
    reuse_host: Option<SharedHost>,
    context: BrowsingContextId,
    /// The context's WindowProxy key. `None` on a context's first document,
    /// where the new realm's own id becomes the key.
    key: Option<ContextKey>,
    document_url: String,
    about_base_url: Option<String>,
    source: Option<String>,
    scripts: bool,
    lazy: bool,
    /// The initial empty document is complete; its container fires load after
    /// realm construction returns.
    initial_blank: bool,
    referrer_policy: String,
    response_headers: Vec<(String, String)>,
    viewport_size: (f32, f32),
    seams: HostSeams,
}

/// Create a realm and a `Document` for `plan`'s browsing context, install the
/// window surface on it, give it the context's `WindowProxy`, and queue the
/// document load. Re-enterable: the initial load of a frame and every later
/// navigation of it both arrive here, and the context, its container element
/// and its proxy are the same objects across all of them.
///
/// The realm is left registered on success. On failure everything it registered
/// is unwound, but the browsing context is the caller's to dispose of - a failed
/// navigation must not destroy a context that a failed *creation* must.
fn open_document_realm<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    plan: DocumentPlan,
) -> Result<RealmId, RealmError> {
    let DocumentPlan {
        encoding,
        decode_options,
        container,
        reuse_host,
        context,
        key,
        document_url,
        about_base_url,
        source,
        scripts,
        lazy,
        initial_blank,
        referrer_policy,
        response_headers,
        viewport_size,
        seams,
    } = plan;
    let shared_timers = agent
        .borrow()
        .timer_state
        .clone()
        .ok_or(RealmError::Refused("agent timer state is unavailable"))?;
    // A nested document also needs a secure parent; set before the realm's
    // surfaces install, since they read it to expose `[SecureContext]` members.
    let parent_secure = container.as_ref().and_then(|(realm, _)| {
        agent.borrow().hosts.get(realm).map(|host| host.borrow().secure_context)
    });
    let inherited_body_load_policy = matches!(document_url.as_str(), "about:blank" | "about:srcdoc")
        && container.as_ref().is_some_and(|(realm, _)| {
            let parent = agent.borrow().hosts.get(realm).cloned();
            parent.is_some_and(|parent| crate::dom::body_load::policy_blocks_body_load(&parent.borrow()))
        });
    let secure_context =
        crate::secure_context::for_document(&document_url, parent_secure, seams.secure_context);
    let mut fresh = HostState {
        dom: ScriptedDom::from_serialized_document(
            "<!doctype html><html><head></head><body></body></html>",
        ),
        base_url: Some(document_url),
        about_base_url,
        document_response_headers: response_headers,
        fetch: seams.fetch,
        script_loader: seams.script_loader,
        websocket: seams.websocket,
        webrtc_factory: seams.webrtc_factory,
        worker_wake: seams.worker_wake,
        worker_resource_wake: seams.worker_resource_wake,
        agent: Rc::downgrade(agent),
        viewport_size,
        worker_spawn: Some(crate::worker::worker_main::<E> as fn(_)),
        secure_context,
        ..HostState::default()
    };
    let document = fresh.dom.document();
    fresh.markup.body_load_scripting_disabled = !scripts;
    fresh.markup.body_load_inline_blocked = inherited_body_load_policy;
    fresh.dom.set_document_encoding(document, encoding);
    fresh.dom.set_html_decode_options(decode_options);
    if initial_blank {
        fresh.markup.ready_state = crate::ReadyState::Complete;
    }
    // A top-level navigation writes the new document's state *into* the cell the
    // embedder already holds; everything else allocates one. Either way the old
    // `HostState` is dropped here and nothing of the outgoing document survives
    // but the seams copied into `fresh` above.
    let child_host = match reuse_host {
        Some(cell) => {
            *cell.borrow_mut() = fresh;
            cell
        },
        None => Rc::new(RefCell::new(fresh)),
    };
    let child_for_install = child_host.clone();
    let mut attempted_realm = None;
    let result = E::create_realm_from_call(cx, child_host, |child| {
        let realm = child.current_realm();
        attempted_realm = Some(realm);
        {
            let mut a = agent.borrow_mut();
            a.register(realm, child_for_install.clone());
            a.frames.contexts.insert(realm, context);
            if let Some((parent, _)) = container {
                a.frames
                    .snapshot_ancestor_origins(realm, parent, &referrer_policy);
            }
            match container {
                Some((parent, owner)) => {
                    a.frames.records.insert(
                        realm,
                        FrameRecord {
                            parent,
                            owner,
                            source,
                            scripts,
                            lazy,
                            load_started: initial_blank,
                            parsed: initial_blank,
                            loaded: initial_blank,
                        },
                    );
                },
                // The top-level context: no container, so no record. The
                // document's source waits here instead, for `__loadTopDocument`.
                None => {
                    a.frames.set_top_realm(realm);
                    a.frames.pending_top_load = source.map(|source| (source, scripts));
                },
            }
            // A navigation keeps the context's key, which is what carries the
            // WindowProxy's identity from the old document to this one.
            a.frames.bind_context(realm, key.unwrap_or(realm));
        }
        // Before anything authored is evaluated in this realm:
        // `finish_global_this` is an initialization, and the first line of
        // authored code closes its window.
        let context_key = key.unwrap_or(realm);
        install_window_proxy_from_call::<E>(child, context_key)?;
        let initialize_host = agent.borrow().child_host_initializer.clone();
        if let Some(initialize) = initialize_host {
            initialize(realm, &child_for_install);
        }
        E::set_global_from_call(
            child,
            "__agentTimers",
            shared_timers
                .downcast_ref::<E::Value>()
                .expect("agent engine"),
        )?;
        E::eval_from_call(child, &format!("globalThis.__realmId={realm}"))?;
        if let Err(error) = crate::install_host_surface::<E>(
            &mut Surface::<E>::Callback(child),
            crate::GlobalScopeKind::Window,
        ) {
            return Err(match error {
                SurfaceError::Realm(error) => error,
                SurfaceError::Engine(error) => RealmError::Engine(format!("{error:?}")),
            });
        }
        match E::install_webassembly_from_call(child) {
            Ok(()) => {
                E::eval_from_call(child, crate::WASM_STREAMING)?;
            },
            Err(script_engine_api::WasmInstallError::Unsupported) => {},
            Err(script_engine_api::WasmInstallError::Engine(message)) => {
                return Err(RealmError::Engine(message));
            },
        }
        crate::capture_task_hooks_from_call::<E>(child, agent, realm)?;
        E::eval_from_call(
            child,
            &format!(
                "{} delete globalThis.__agentTimers; delete globalThis.__realmId;",
                crate::BOOTSTRAP_HANDOFFS,
            ),
        )?;
        // The realm has a surface now, so the context's WindowProxy can take
        // this realm's host hook - the native its cross-origin branch
        // dispatches through. Replaced on every navigation, so it never
        // outlives the realm that owns it.
        bind_window_proxy_hooks_from_call::<E>(child, context_key)?;
        if !lazy && !initial_blank {
            E::eval_from_call(
                child,
                match container {
                    Some(_) => "setTimeout(function(){ __loadFrameDocument(); },0)",
                    None => "setTimeout(function(){ __loadTopDocument(); },0)",
                },
            )?;
        }
        Ok(())
    });
    if result.is_err() {
        if let Some(realm) = attempted_realm {
            let cancel = agent.borrow().cancel_realm_tasks.clone();
            if let Some(cancel) = cancel.as_ref().and_then(|value| value.downcast_ref::<E::Value>()) {
                if let Ok(id) = cx.make_string(&realm.to_string()) {
                    let _ = invoke::<E>(cx, cancel, &[id]);
                }
            }
            crate::webrtc::discard_from_call::<E>(cx, agent, realm);
            let mut agent = agent.borrow_mut();
            agent.dom_adoption.remove_realm(realm);
            if let Some(host) = agent.hosts.remove(&realm) { crate::webrtc::revoke(&host); }
            agent.task_hooks.retain(|(owner, _), _| *owner != realm);
            agent.opaque_roots.remove(&realm);
            agent.frames.contexts.remove(&realm);
            agent.frames.records.remove(&realm);
            agent.frames.ancestor_origins.remove(&realm);
            agent.frames.release_context(realm);
        }
    }
    result
}

struct LoadFrameDocument;
impl<E: ScriptEngine> NativeFn<E> for LoadFrameDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(h) = host::<E>(cx) else {
            return Ok(cx.undefined());
        };
        let Some(agent) = h.borrow().agent.upgrade() else {
            return Ok(cx.undefined());
        };
        let realm = cx.current_realm();
        let facts = {
            let mut a = agent.borrow_mut();
            a.frames.records.get_mut(&realm).and_then(|record| {
                if record.lazy || record.load_started {
                    return None;
                }
                record.load_started = true;
                Some((
                    record.parent,
                    record.owner,
                    record.source.take(),
                    record.scripts,
                ))
            })
        };
        let Some((parent, owner, source, scripts)) = facts else {
            return Ok(cx.undefined());
        };
        let completion_ancestors = agent.borrow().frames.ancestor_chain(parent);
        let parent_host = agent.borrow().hosts.get(&parent).cloned();
        let connected = parent_host.is_some_and(|host| host.borrow_mut().is_connected_node(owner));
        if let Some(source) = source.filter(|_| connected) {
            if !source.is_empty() {
                if scripts {
                    eval::<E>(
                        cx,
                        &format!(
                            "document.open();document.write({});document.close();",
                            crate::js_str(&source)
                        ),
                    )?;
                } else {
                    let parsed = ScriptedDom::from_serialized_document(&source);
                    {
                        let mut h = h.borrow_mut();
                        let root = h.dom.document();
                        let children: Vec<_> = h.dom.dom_children(root).collect();
                        for child in children {
                            h.dom.remove_child(child);
                        }
                        crate::dom::clone_into(&parsed, parsed.document(), &mut h.dom, root);
                    }
                    eval::<E>(cx, "__rebindDocument();__refreshNamedProperties();")?;
                }
            }
        }
        let still_live = {
            let mut a = agent.borrow_mut();
            if let Some(record) = a.frames.records.get_mut(&realm) {
                record.parsed = true;
                // Cancel only this pending initial load. Retain its realm/identity,
                // but release the parent's barrier without running source or events.
                record.loaded = !connected;
                true
            } else {
                false
            }
        };
        if !still_live {
            // The parser script removed this iframe or an ancestor. Choose the
            // nearest surviving container realm: removal queued destruction on
            // that realm's timer queue, so this continuation is ordered after
            // teardown even when other realms have pending timers.
            schedule_detached_frame_completion::<E>(cx, &agent, &completion_ancestors)?;
            return Ok(cx.undefined());
        }
        // Parsing creates descendants synchronously, but their document tasks
        // run later. A completed descendant releases its waiting ancestors only
        // after both of its load events have been delivered.
        complete_frame_load_chain::<E>(cx, &agent, if connected { realm } else { parent })?;
        Ok(cx.undefined())
    }
}

/// Continue a parsed document's load walk from a live child or from the parent
/// of a child that was detached while its parser script was running.
fn complete_frame_load_chain<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    mut completing: RealmId,
) -> Result<(), E::Error> {
    let top_realm = agent.borrow().frames.top_realm();
    loop {
        if completing == top_realm {
            let main_host = {
                let mut a = agent.borrow_mut();
                let waiting = a
                    .frames
                    .records
                    .values()
                    .any(|record| record.parent == top_realm && !record.lazy && !record.loaded);
                if a.frames.pending_main_load && !waiting {
                    a.frames.pending_main_load = false;
                    // Image requests still delaying the load finish it.
                    a.hosts
                        .get(&top_realm)
                        .cloned()
                        .filter(|host| !host.borrow_mut().canvas.defer_load_for_images())
                } else {
                    None
                }
            };
            if let Some(main_host) = main_host {
                main_host.borrow_mut().markup.ready_state = crate::ReadyState::Complete;
                dispatch_user_agent_event_in_realm::<E>(
                    cx,
                    top_realm,
                    "document",
                    "readystatechange",
                    false,
                )?;
                dispatch_user_agent_event_in_realm::<E>(cx, top_realm, "window", "load", false)?;
            }
            break;
        }
        let ready = {
            let mut a = agent.borrow_mut();
            let waiting = a
                .frames
                .records
                .values()
                .any(|record| record.parent == completing && !record.lazy && !record.loaded);
            a.frames.records.get_mut(&completing).and_then(|record| {
                if !record.parsed || record.loaded || waiting {
                    return None;
                }
                // Set before callbacks to make reentrant native calls inert.
                record.loaded = true;
                Some((record.parent, record.owner))
            })
        };
        let Some((parent, owner)) = ready else { break };
        // Capture before dispatch. The callback may remove this context's
        // owner or any ancestor, but the current script still needs to finish
        // and a surviving ancestor may still be waiting on this load walk.
        let completion_ancestors = agent.borrow().frames.ancestor_chain(parent);
        dispatch_user_agent_event_in_realm::<E>(cx, completing, "window", "load", false)?;
        let still_live = agent.borrow().frames.records.contains_key(&completing);
        if !still_live {
            // A Window load listener can itself remove this iframe or an
            // ancestor. Keep its script run-to-completion, then let the
            // already queued destroy task run before continuing the ancestor
            // load walk. Do not dispatch the detached owner element's load.
            schedule_detached_frame_completion::<E>(cx, agent, &completion_ancestors)?;
            return Ok(());
        }
        let owner_target = realm_eval::<E>(
            cx,
            parent,
            &format!(
                "__frameElementById({})",
                crate::js_str(&owner.raw().to_string())
            ),
        )?;
        crate::dom::adoption::dispatch_user_agent_event_from_call::<E>(
            cx,
            parent,
            owner_target,
            "load",
            false,
        )?;
        if (parent != top_realm && !agent.borrow().frames.records.contains_key(&parent))
            || !agent.borrow().frames.records.contains_key(&completing)
        {
            // An owner-element load handler can itself remove this document
            // or one of its ancestors. Continue only after that destruction.
            schedule_detached_frame_completion::<E>(cx, agent, &completion_ancestors)?;
            return Ok(());
        }
        completing = parent;
    }
    Ok(())
}

/// Deferred after `DiscardFrame`'s already queued teardown task. It releases the
/// detached child's parent barrier without dispatching the child's own load.
struct CompleteDetachedFrameLoad;
impl<E: ScriptEngine> NativeFn<E> for CompleteDetachedFrameLoad {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        let realm = cx.current_realm();
        complete_frame_load_chain::<E>(cx, &agent, realm)?;
        Ok(cx.undefined())
    }
}

/// `__loadTopDocument()` - the top-level context's `__loadFrameDocument`.
///
/// A child's version has to check that its container is still connected, ask
/// its parent's host for the source and release the parent's load barrier.
/// The top-level context has no container and no parent, so what is left is the
/// part that matters: parse the fetched source into this realm with scripts
/// interleaved, exactly the way a child's document is parsed - through
/// `document.open()` / `write` / `close()`, which is what runs the document's
/// scripts at their parse positions - then complete the document and fire
/// `load` at the Window.
struct LoadTopDocument;

impl<E: ScriptEngine> NativeFn<E> for LoadTopDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(h) = host::<E>(cx) else {
            return Ok(cx.undefined());
        };
        let Some(agent) = h.borrow().agent.upgrade() else {
            return Ok(cx.undefined());
        };
        let realm = cx.current_realm();
        // A navigation that landed after this task was queued has already moved
        // the top realm on; this one is stale and does nothing.
        if agent.borrow().frames.top_realm() != realm {
            return Ok(cx.undefined());
        }
        let pending = agent.borrow_mut().frames.pending_top_load.take();
        if let Some((source, scripts)) = pending.filter(|(source, _)| !source.is_empty()) {
            if scripts {
                eval::<E>(
                    cx,
                    &format!(
                        "document.open();document.write({});document.close();",
                        crate::js_str(&source)
                    ),
                )?;
            } else {
                let parsed = ScriptedDom::from_serialized_document(&source);
                {
                    let mut host = h.borrow_mut();
                    let root = host.dom.document();
                    let children: Vec<_> = host.dom.dom_children(root).collect();
                    for child in children {
                        host.dom.remove_child(child);
                    }
                    crate::dom::clone_into(&parsed, parsed.document(), &mut host.dom, root);
                }
                eval::<E>(cx, "__rebindDocument();__refreshNamedProperties();")?;
            }
        }
        // A document whose parse created frames waits for them; the last of them
        // completes it through `LoadFrameDocument`'s walk, which ends at the top
        // realm and fires exactly this pair. Image requests wait the same way.
        let images = h.borrow_mut().canvas.defer_load_for_images();
        if agent.borrow_mut().frames.defer_main_load() || images {
            return Ok(cx.undefined());
        }
        h.borrow_mut().markup.ready_state = crate::ReadyState::Complete;
        dispatch_user_agent_event_in_realm::<E>(cx, realm, "document", "readystatechange", false)?;
        dispatch_user_agent_event_in_realm::<E>(cx, realm, "window", "load", false)?;
        Ok(cx.undefined())
    }
}
struct WindowRelation;
impl<E: ScriptEngine> NativeFn<E> for WindowRelation {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let key = cx.arg(0);
        let key = cx.value_to_string(&key)?;
        let realm = cx.current_realm();
        let Some(h) = host::<E>(cx) else {
            return Ok(cx.make_null());
        };
        let Some(agent) = h.borrow().agent.upgrade() else {
            return Ok(cx.make_null());
        };
        if key == "frameElement" {
            // The container's content navigable is severed synchronously by
            // removal, even while parent/top remain available to the current
            // script until its queued destruction task runs.
            let relation = agent
                .borrow()
                .frames
                .records
                .get(&realm)
                .map(|r| (r.parent, r.owner));
            let Some((parent, owner)) = relation else {
                return Ok(cx.make_null());
            };
            if !agent.borrow().frames.same_origin(realm, parent) {
                return Ok(cx.make_null());
            }
            return realm_eval::<E>(
                cx,
                parent,
                &format!(
                    "__frameElementById({})",
                    crate::js_str(&owner.raw().to_string())
                ),
            );
        }
        let relation = agent
            .borrow()
            .frames
            .relation_record(realm)
            .map(|r| (r.parent, r.owner));
        let parent = relation.map(|r| r.0).unwrap_or(realm);
        let top_realm = agent.borrow().frames.top_realm();
        view::<E>(cx, if key == "top" { top_realm } else { parent })
    }
}

/// One property of the browsing context whose current realm is `target`, as
/// seen from `viewer`. The whole of the cross-origin-accessible surface plus
/// the indexed child contexts; anything else answers with the
/// `__security_error__` sentinel and the caller turns that into a
/// `SecurityError` built with the accessing realm's intrinsics.
fn window_property<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    viewer: RealmId,
    target: RealmId,
    key: &str,
) -> Result<E::Value, E::Error> {
    let Some(h) = host::<E>(cx) else {
        return Ok(cx.make_null());
    };
    let Some(agent) = h.borrow().agent.upgrade() else {
        return Ok(cx.make_null());
    };
    if matches!(key, "window" | "self" | "frames") {
        return view_from::<E>(cx, viewer, target);
    }
    if key == "parent" || key == "top" {
        // A discarded context has no parent and no top: HTML's `parent` and
        // `top` are defined over the navigable's *parent*/*top* navigable, and
        // a destroyed one has neither. The top-level realm always has both,
        // and it is the frame table's top realm, not the engine's root realm.
        let (parent, top) = {
            let a = agent.borrow();
            (
                a.frames.relation_record(target).map(|r| r.parent),
                a.frames.top_realm(),
            )
        };
        let Some(parent) = parent.or((target == top).then_some(top)) else {
            return Ok(cx.make_null());
        };
        let to = if key == "top" { top } else { parent };
        return view_from::<E>(cx, viewer, to);
    }
    if key == "opener" {
        return Ok(cx.make_null());
    }
    if key == "closed" {
        let live = {
            let a = agent.borrow();
            a.frames.records.contains_key(&target)
                || a.frames.detached_relations.contains_key(&target)
                || target == a.frames.top_realm()
        };
        return eval::<E>(cx, if live { "false" } else { "true" });
    }
    if key == "length" {
        let n = agent
            .borrow()
            .frames
            .records
            .values()
            .filter(|r| r.parent == target)
            .count();
        return eval::<E>(cx, &n.to_string());
    }
    if let Ok(index) = key.parse::<usize>() {
        let child = agent
            .borrow()
            .frames
            .records
            .iter()
            .filter(|(_, r)| r.parent == target)
            .nth(index)
            .map(|(&id, _)| id);
        return match child {
            Some(id) => view_from::<E>(cx, viewer, id),
            None => security_error::<E>(cx),
        };
    }
    security_error::<E>(cx)
}

/// The realm of the child of `target` whose container carries `name`. Named
/// access to a child browsing context is cross-origin-accessible, so this is
/// resolved through the tree rather than through the parent's DOM.
fn named_child<E: ScriptEngine>(
    cx: &E::CallCx<'_>,
    target: RealmId,
    name: &str,
) -> Option<RealmId> {
    let agent = host::<E>(cx)?.borrow().agent.upgrade()?;
    let agent = agent.borrow();
    let frames = &agent.frames;
    let tree = frames.tree.as_ref()?;
    let context = *frames.contexts.get(&target)?;
    let child = tree.named_frame(context, name)?;
    frames
        .contexts
        .iter()
        .find_map(|(&realm, &id)| (id == child).then_some(realm))
}

struct WindowProperty;
impl<E: ScriptEngine> NativeFn<E> for WindowProperty {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = cx.arg(0);
        let target = cx
            .value_to_string(&id)?
            .parse::<RealmId>()
            .unwrap_or(MAIN_REALM);
        let key = cx.arg(1);
        let key = cx.value_to_string(&key)?;
        let viewer = cx.current_realm();
        window_property::<E>(cx, viewer, target, &key)
    }
}

/// The host half of the `WindowProxy`'s cross-origin branch. The handler runs
/// in the realm its proxy was built in, not in the accessing one, so every
/// operation carries the accessing realm the adapter stamped on the way in;
/// nothing here reads an ambient realm.
///
/// `__windowProxyHost(operation, a, b, c, d)`:
///
/// - `sameOrigin(from, target)` -> `"true"` / `"false"`, compared through the
///   browsing-context tree against the target's *current* document origin.
/// - `denied(from)` -> a `SecurityError` `DOMException` built with `from`'s
///   intrinsics, for the handler to throw.
/// - `property(target, key, from)` -> one cross-origin-accessible value.
/// - `named(target, key, from)` -> the named child context's `WindowProxy`.
/// - `post(target, message, options, transfer, from)`.
/// - `navigate(target, url, mode, from)` -> `location.href =` / `replace()`
///   across origins.
struct WindowProxyHost;
impl<E: ScriptEngine> NativeFn<E> for WindowProxyHost {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let operation = cx.arg(0);
        let operation = cx.value_to_string(&operation)?;
        let realm_arg = |cx: &mut E::CallCx<'_>, index: usize| -> Result<RealmId, E::Error> {
            let value = cx.arg(index);
            Ok(cx
                .value_to_string(&value)?
                .parse::<RealmId>()
                .unwrap_or(MAIN_REALM))
        };
        match operation.as_str() {
            "sameOrigin" => {
                let from = realm_arg(cx, 1)?;
                let target = realm_arg(cx, 2)?;
                let same = host::<E>(cx)
                    .and_then(|h| h.borrow().agent.upgrade())
                    .map(|agent| agent.borrow().frames.same_origin(from, target))
                    .unwrap_or(true);
                eval::<E>(cx, if same { "true" } else { "false" })
            },
            "denied" => {
                let from = realm_arg(cx, 1)?;
                realm_eval::<E>(
                    cx,
                    from,
                    "new DOMException('Cross-origin window access is denied', 'SecurityError')",
                )
            },
            "property" => {
                let target = realm_arg(cx, 1)?;
                let key = cx.arg(2);
                let key = cx.value_to_string(&key)?;
                let from = realm_arg(cx, 3)?;
                window_property::<E>(cx, from, target, &key)
            },
            "named" => {
                let target = realm_arg(cx, 1)?;
                let key = cx.arg(2);
                let key = cx.value_to_string(&key)?;
                let from = realm_arg(cx, 3)?;
                match named_child::<E>(cx, target, &key) {
                    Some(child) => view_from::<E>(cx, from, child),
                    None => Ok(cx.make_null()),
                }
            },
            "post" => {
                let target = realm_arg(cx, 1)?;
                let from = realm_arg(cx, 5)?;
                post_message::<E>(cx, from, target, 2)
            },
            "navigate" => {
                let target = realm_arg(cx, 1)?;
                let url = cx.arg(2);
                let url = cx.value_to_string(&url)?;
                let mode = cx.arg(3);
                let mode = cx.value_to_string(&mode)?;
                let from = realm_arg(cx, 4)?;
                navigate_context::<E>(cx, from, target, &url, mode == "replace")
            },
            _ => Ok(cx.undefined()),
        }
    }
}

/// Run `f` against the browsing context `realm` is showing, if this agent has
/// a context tree at all. A bare runtime - one that never made a frame and
/// never posted a message - has none, and its `history` falls back to the
/// per-document list in [`HostState`].
pub(crate) fn with_context<E: ScriptEngine, R>(
    cx: &E::CallCx<'_>,
    realm: RealmId,
    f: impl FnOnce(&mut browsing_context_api::BrowsingContext) -> R,
) -> Option<R> {
    let agent = host::<E>(cx)?.borrow().agent.upgrade()?;
    let mut agent = agent.borrow_mut();
    let id = *agent.frames.contexts.get(&realm)?;
    let tree = agent.frames.tree.as_mut()?;
    Some(f(tree.get_mut(id)?))
}

/// The explicit history profile for a Window realm without a context tree.
/// It uses `SessionHistory`, and `initialize` transfers the top realm's owner
/// into the browsing context instead of dropping its earlier entries.
pub(crate) fn with_bare_history<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&mut SessionHistory) -> R,
) -> Option<R> {
    let host = host::<E>(cx)?;
    let host = host.borrow();
    let agent = host.agent.upgrade()?;
    let url = host.base_url.clone().unwrap_or_else(|| "about:blank".into());
    drop(host);
    let mut agent = agent.borrow_mut();
    let history = agent.frames.bare_histories.entry(cx.current_realm()).or_insert_with(|| {
        SessionHistory::new(HistoryEntry::for_url(url))
    });
    Some(f(history))
}

/// Resolve an existing navigable only. Auxiliary-context creation remains host-owned.
pub(crate) fn navigation_target<E: ScriptEngine>(
    cx: &E::CallCx<'_>,
    from: RealmId,
    name: &str,
) -> Option<RealmId> {
    let agent = host::<E>(cx)?.borrow().agent.upgrade()?;
    let agent = agent.borrow();
    let frames = &agent.frames;
    if name.is_empty() || name.eq_ignore_ascii_case("_self") {
        return Some(from);
    }
    if frames.tree.is_none()
        && from == frames.top_realm()
        && (name.eq_ignore_ascii_case("_parent") || name.eq_ignore_ascii_case("_top"))
    {
        return Some(from);
    }
    let tree = frames.tree.as_ref()?;
    let source = *frames.contexts.get(&from)?;
    let target = if name.eq_ignore_ascii_case("_parent") {
        tree.parent_of(source).unwrap_or(source)
    } else if name.eq_ignore_ascii_case("_top") {
        tree.top_of(source)?
    } else if name.eq_ignore_ascii_case("_blank") {
        return None;
    } else {
        // A removed frame stays in the tree until its queued teardown, but it
        // stopped being a navigable at detach: only serving contexts match.
        tree.iter()
            .find(|context| {
                context.name() == name && frames.contexts.values().any(|&id| id == context.id())
            })?
            .id()
    };
    let sandbox = tree.get(source)?.sandbox();
    if target != source
        && tree.parent_of(target).is_some()
        && sandbox.contains(SandboxFlags::NAVIGATION)
    {
        let mut ancestor = tree.parent_of(target);
        while ancestor.is_some_and(|id| id != source) {
            ancestor = ancestor.and_then(|id| tree.parent_of(id));
        }
        if ancestor != Some(source) {
            return None;
        }
    }
    if target != source
        && tree.parent_of(target).is_none()
        && sandbox.contains(SandboxFlags::TOP_NAVIGATION)
    {
        return None;
    }
    frames
        .contexts
        .iter()
        .find_map(|(&realm, &context)| (context == target).then_some(realm))
}

/// A history traversal to a different document reuses the normal navigation
/// lifecycle while keeping the selected entry and its serialized state.
pub(crate) fn navigate_history_entry<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    url: &str,
    traversal: HistoryTraversal,
) -> Result<E::Value, E::Error> {
    queue_navigation::<E>(
        cx, realm, realm, navigation_get(url), true, NavigationSource::Document, Some(traversal),
    )
}

/// A URL with its fragment removed. Two URLs that agree here and differ in
/// their fragment are a fragment navigation: same document, new URL, one
/// `hashchange`.
fn without_fragment(url: &str) -> &str {
    match url.find('#') {
        Some(index) => &url[..index],
        None => url,
    }
}

/// Initial URL for a document without a host base URL.
const NO_DOCUMENT_URL: &str = "about:blank";

/// HTML's "navigate", as far as a browsing context in this agent is concerned.
///
/// A fragment-only navigation is performed here and now: it keeps the document,
/// so there is nothing to unload and nothing to discard. Anything else is
/// queued, because a document-replacing navigation ends by discarding the realm
/// it was asked from - `location.href = ...` runs in exactly that realm - and a
/// realm cannot free the frame it is running in. The queue is drained by
/// `__runNavigations`, from a task on a realm that survives.
pub(crate) fn navigate_context<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    from: RealmId,
    target: RealmId,
    input: &str,
    replace: bool,
) -> Result<E::Value, E::Error> {
    navigate_request::<E>(cx, from, target, navigation_get(input), replace)
}

fn navigation_get(url: &str) -> crate::FetchRequest {
    crate::FetchRequest {
        url: url.into(),
        method: "GET".into(),
        headers: Vec::new(),
        body: None,
        cache: "default".into(),
        redirect: "follow".into(),
        mode: "navigate".into(),
        referrer: String::new(),
        referrer_policy: String::new(),
        credentials: "include".into(),
        integrity: String::new(),
        upgrade_insecure_requests: false,
        block_all_mixed_content: false,
    }
}

/// Queue a complete document request on the existing navigation lifecycle.
pub(crate) fn navigate_request<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>, from: RealmId, target: RealmId,
    request: crate::FetchRequest, replace: bool,
) -> Result<E::Value, E::Error> {
    queue_navigation::<E>(cx, from, target, request, replace, NavigationSource::Document, None)
}

pub(crate) fn navigate_form_request<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>, from: RealmId, target: RealmId,
    request: crate::FetchRequest, replace: bool, source_form: NodeId,
) -> Result<E::Value, E::Error> {
    queue_navigation::<E>(cx, from, target, request, replace, NavigationSource::Form(source_form), None)
}

enum NavigationSource {
    Document,
    Form(NodeId),
    FrameSource,
}

fn queue_navigation<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>, from: RealmId, target: RealmId,
    mut request: crate::FetchRequest, replace: bool, source: NavigationSource,
    history_traversal: Option<HistoryTraversal>,
) -> Result<E::Value, E::Error> {
    let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return Ok(cx.undefined());
    };
    let source_form = match source {
        NavigationSource::Form(id) => Some(id),
        _ => None,
    };
    let frame_source = matches!(source, NavigationSource::FrameSource);
    let (source_base, target_base) = {
        let a = agent.borrow();
        (
            a.hosts
                .get(&from)
                .and_then(|host| host.borrow().document_base_url()),
            a.hosts
                .get(&target)
                .and_then(|host| host.borrow().base_url.clone()),
        )
    };
    // A realm has a browsing context when it carries a `FrameRecord` (a child)
    // or is the top-level context's own realm. Anything else - a removed
    // frame's `Location`, which keeps answering after its context is gone -
    // navigates nothing at all. Decided before the fragment and same-URL
    // branches below, because a dead context must not fire `hashchange` or
    // move a history entry either.
    let container = {
        let a = agent.borrow();
        match a.frames.records.get(&target) {
            Some(record) => Some(record.parent),
            None if target == a.frames.top_realm() => None,
            None => return Ok(cx.undefined()),
        }
    };
    if frame_source {
        // A newer attribute value supersedes work queued for this context,
        // even when the newer navigation fails or keeps the current document.
        agent.borrow_mut().frames.pending_navigations.retain(|plan| {
            !plan.frame_source || plan.target != target
        });
    }
    // Resolve against the initiator's fallback base, while same-document
    // comparisons below use the target's visible document URL. A top-level
    // document without an inherited base still resolves against about:blank,
    // so a fragment input is not mistaken for a new opaque document URL.
    let url = crate::fetch::resolve_against(
        Some(source_base.as_deref().unwrap_or(NO_DOCUMENT_URL)),
        &request.url,
    );
    request.url = url.clone();
    // A `javascript:` URL is not a navigation: HTML evaluates it against the
    // target's Document and, whatever it returns, never unloads, never joins
    // the session history and never fires `load`. genet does not evaluate one
    // at all, so the whole of it is to do nothing.
    if url.len() >= 11 && url[..11].eq_ignore_ascii_case("javascript:") {
        return Ok(cx.undefined());
    }
    let current = target_base.unwrap_or_else(|| NO_DOCUMENT_URL.into());
    if history_traversal.is_none() && source_form.is_none() && request.method == "GET"
        && request.body.is_none()
        && without_fragment(&url) == without_fragment(&current)
        && url != current
    {
        return navigate_fragment::<E>(cx, &agent, target, &url, &current, replace);
    }
    if history_traversal.is_none() && source_form.is_none() && request.method == "GET" && request.body.is_none() && url == current && url.contains('#') {
        // Same URL including the fragment: HTML performs the navigation but
        // fires no `hashchange`.
        return Ok(cx.undefined());
    }
    // The queue is drained on the container's realm, which by construction
    // outlives the subtree being replaced - the same route the initial load and
    // the teardown both take. A top-level context has no container, so it takes
    // the route next door, which drains on the bootstrap realm instead.
    let Some(container) = container else {
        return navigate_top_level::<E>(cx, &agent, target, request, replace, source_base, source_form.map(|id| (from, id)), history_traversal);
    };
    let referrer_policy = {
        let a = agent.borrow();
        a.frames
            .records
            .get(&target)
            .map(|record| iframe_referrer_policy(&a, record.parent, record.owner))
            .unwrap_or_default()
    };
    if let Some(form) = source_form {
        agent.borrow_mut().frames.pending_navigations.retain(|plan| plan.source_form.map(|(_, id)| id) != Some(form));
    }
    agent
        .borrow_mut()
        .frames
        .pending_navigations
        .push(PendingNavigation {
            target,
            request,
            replace,
            history_traversal,
            referrer_policy,
            about_base_url: source_base,
            source_form: source_form.map(|id| (from, id)),
            frame_source,
        });
    realm_eval::<E>(
        cx,
        container,
        "setTimeout(function(){ __runNavigations(); },0)",
    )?;
    Ok(cx.undefined())
}

/// A fragment navigation: the document stays, its URL moves, the session
/// history joins, and one `hashchange` is fired at the Window.
fn navigate_fragment<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    target: RealmId,
    url: &str,
    current: &str,
    replace: bool,
) -> Result<E::Value, E::Error> {
    {
        let mut a = agent.borrow_mut();
        if let Some(host) = a.hosts.get(&target) {
            host.borrow().document_base_url();
            host.borrow_mut().base_url = Some(url.to_owned());
        }
        let context = a.frames.contexts.get(&target).copied();
        if let (Some(context), Some(tree)) = (context, a.frames.tree.as_mut()) {
            if let Some(context) = tree.get_mut(context) {
                // A fragment navigation keeps the document, so its entry
                // carries the same document stamp - traversing back to it must
                // not reload.
                let entry = browsing_context_api::HistoryEntry::for_url(url.to_owned())
                    .in_document(context.document_serial());
                if replace {
                    context.history_mut().replace(entry);
                } else {
                    context.history_mut().push(entry);
                }
                context.set_document_url(url.to_owned());
            }
        }
    }
    realm_eval::<E>(
        cx,
        target,
        &format!(
            "(function(o,n){{var e=new Event('hashchange');             Object.defineProperty(e,'oldURL',{{value:o,enumerable:true,configurable:true}});             Object.defineProperty(e,'newURL',{{value:n,enumerable:true,configurable:true}});             window.dispatchEvent(e);}})({},{})",
            crate::js_str(current),
            crate::js_str(url)
        ),
    )?;
    Ok(cx.undefined())
}

/// A top-level, document-replacing navigation.
///
/// One thing makes this different from a child's, and it is the first thing:
/// the host policy hook decides whether the navigation may proceed at all. A
/// child is never asked. Past that decision the route is a child's exactly -
/// the navigation is queued and performed by `perform_navigation`, which
/// unloads, opens a new realm and `Document` through `open_document_realm`,
/// rebinds the context's `WindowProxy` and parses.
///
/// The drain runs on [`MAIN_REALM`], the agent's bootstrap realm. For a child
/// that task goes on the container's realm, which outlives the subtree being
/// replaced; a top-level context has no container, and the bootstrap realm is
/// the one realm in the agent that is guaranteed to outlive every document -
/// which is the whole reason it was separated from the top document's.
fn navigate_top_level<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    target: RealmId,
    request: crate::FetchRequest,
    replace: bool,
    about_base_url: Option<String>,
    source_form: Option<(RealmId, NodeId)>,
    history_traversal: Option<HistoryTraversal>,
) -> Result<E::Value, E::Error> {
    let url = &request.url;
    // HTML abandons a navigation whose URL does not parse. A child could still
    // be pointed at an opaque string and reach the loader with it; the top-level
    // context cannot - there is no container to rebuild it from - so an input
    // that survived resolution unparsed (a relative URL against a document URL
    // that cannot be a base, `http://:`, and the rest) stops here rather than
    // unloading the document to go nowhere.
    if url::Url::parse(url).is_err() {
        return Ok(cx.undefined());
    }
    let allowed = agent
        .borrow()
        .top_level_navigation_policy
        .as_ref()
        .map(|policy| policy(url))
        .unwrap_or(true);
    if !allowed {
        return Ok(cx.undefined());
    }
    // A document with no frames has never needed a browsing-context tree, and
    // until now the top-level context never needed one either - it could not be
    // navigated. It can be, and the navigation has to join a session history, so
    // the tree is built here if nothing built it earlier, rooted at the URL the
    // top document was loaded with. `initialize` is a no-op once a tree exists.
    {
        let base = agent
            .borrow()
            .hosts
            .get(&target)
            .and_then(|host| host.borrow().base_url.clone())
            .unwrap_or_else(|| NO_DOCUMENT_URL.into());
        agent.borrow_mut().frames.initialize(&base);
    }
    if let Some((_, form)) = source_form {
        agent.borrow_mut().frames.pending_navigations.retain(|plan| plan.source_form.map(|(_, id)| id) != Some(form));
    }
    agent
        .borrow_mut()
        .frames
        .pending_navigations
        .push(PendingNavigation {
            target,
            request,
            replace,
            history_traversal,
            referrer_policy: String::new(),
            about_base_url,
            source_form,
            frame_source: false,
        });
    realm_eval::<E>(
        cx,
        MAIN_REALM,
        "setTimeout(function(){ __runNavigations(); },0)",
    )?;
    Ok(cx.undefined())
}

/// Notify outgoing documents while their history and context still describe
/// the document being left. Authored handlers can change history, so a queued
/// traversal must revalidate its target after this phase.
fn notify_navigation_unload<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    root: RealmId,
) -> Vec<RealmId> {
    let group = agent.borrow().frames.realm_tree(root);
    for realm in &group {
        let _ = realm_eval::<E>(
            cx,
            *realm,
            "window.dispatchEvent(new Event('pagehide'));             window.dispatchEvent(new Event('unload'))",
        );
    }
    group
}

/// Release the already-notified realms child-first. `root`'s browsing context
/// survives; descendants are removed. The fallible reflector preparation runs
/// before the history transaction commits.
fn release_navigation_realms<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    root: RealmId,
    group: Vec<RealmId>,
    custody: crate::dom::retained::CustodyPlan,
) -> Vec<RealmId> {
    let cancel = agent.borrow().cancel_realm_tasks.clone();
    for realm in group.iter().rev() {
        if *realm != root {
            // A parent may still hold this global. Leave it reporting what HTML
            // says a discarded context reports, before the realm goes.
            let _ = realm_eval::<E>(cx, *realm, "__discardBrowsingContext()");
        }
        if let Some(cancel) = cancel
            .as_ref()
            .and_then(|value| value.downcast_ref::<E::Value>())
        {
            if let Ok(id) = cx.make_string(&realm.to_string()) {
                let _ = invoke::<E>(cx, cancel, &[id]);
            }
        }
        crate::webrtc::discard_from_call::<E>(cx, agent, *realm);
        let context = {
            let mut a = agent.borrow_mut();
            let context = a.frames.contexts.remove(realm);
            a.frames.detached_documents.insert(*realm);
            a.frames.records.remove(realm);
            a.frames.ancestor_origins.remove(realm);
            a.frames.release_context(*realm);
            a.dom_adoption.remove_realm(*realm);
            crate::dom::retained::retire(&mut a, *realm, &custody);
            a.task_hooks.retain(|(owner, _), _| owner != realm);
            a.opaque_roots.remove(realm);
            a.fetch_realms.retain(|_, owner| owner != realm);
            context
        };
        if *realm != root {
            if let Some(context) = context {
                if let Some(tree) = agent.borrow_mut().frames.tree.as_mut() {
                    tree.discard(context);
                }
            }
        }
    }
    group
}

/// Perform one queued navigation: unload, new realm, new `Document`, proxy
/// rebind, interleaved parse. The browsing context, its container element and
/// its `WindowProxy` are the same objects on the other side; everything else is
/// replaced.
fn perform_navigation<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    navigation: PendingNavigation,
) -> Result<(), E::Error> {
    let PendingNavigation {
        target,
        request,
        replace,
        history_traversal,
        referrer_policy,
        about_base_url,
        source_form,
        frame_source,
    } = navigation;
    // A child carries a `FrameRecord`; the top-level context carries none, and
    // that absence is the only thing that distinguishes the two here. Both keep
    // their browsing context, their container (where there is one) and their
    // `WindowProxy` across the navigation.
    let top_level = agent.borrow().frames.top_realm() == target;
    let facts = (|| {
        let a = agent.borrow();
        let context = *a.frames.contexts.get(&target)?;
        let host = a.hosts.get(&target)?.clone();
        match a.frames.records.get(&target) {
            Some(record) => Some((
                Some((record.parent, record.owner)),
                record.scripts,
                context,
                host,
            )),
            None if top_level => Some((None, true, context, host)),
            None => None,
        }
    })();
    // A context destroyed between the request and the task takes its
    // navigation with it.
    let Some((container, scripts, context, outgoing)) = facts else {
        return Ok(());
    };
    let eager_frame_owner = if frame_source {
        let Some((parent, owner)) = container else {
            return Ok(());
        };
        let a = agent.borrow();
        let Some(parent_host) = a.hosts.get(&parent) else {
            return Ok(());
        };
        let host = parent_host.borrow();
        if iframe_attribute(&host, owner, "srcdoc").is_some() {
            return Ok(());
        }
        let lazy = a.frames.records.get(&target).is_some_and(|record| record.lazy)
            || iframe_attribute(&host, owner, "loading")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));
        (parent == a.frames.top_realm() && !lazy).then(|| parent_host.clone())
    } else {
        None
    };
    if let Some(traversal) = &history_traversal {
        let a = agent.borrow();
        let valid = a.frames.tree.as_ref()
            .and_then(|tree| tree.get(context))
            .is_some_and(|context| traversal.matches(context.history()));
        if !valid { return Ok(()); }
    }
    if let Some((realm, _)) = source_form {
        // The planned task records its initiating document, not a requirement
        // that the form remain connected after the algorithm has queued it.
        if !agent.borrow().frames.form_submission_allowed(realm) {
            return Ok(());
        }
        let current = outgoing
            .borrow()
            .base_url
            .clone()
            .unwrap_or_else(|| NO_DOCUMENT_URL.into());
        if request.method == "GET"
            && request.body.is_none()
            && request.url.contains('#')
            && without_fragment(&request.url) == without_fragment(&current)
        {
            if request.url != current {
                navigate_fragment::<E>(cx, agent, target, &request.url, &current, replace)?;
            }
            return Ok(());
        }
    }
    let key = agent.borrow_mut().frames.context_key(target);
    let (seams, viewport_size, loader, decode_options) = {
        let host = outgoing.borrow();
        (
            HostSeams {
                fetch: host.fetch.clone(),
                script_loader: host.script_loader.clone(),
                websocket: host.websocket.clone(),
                webrtc_factory: host.webrtc_factory.clone(),
                worker_wake: host.worker_wake.clone(),
                worker_resource_wake: host.worker_resource_wake.clone(),
                secure_context: host.secure_context,
            },
            host.viewport_size,
            host.script_loader.clone(),
            host.dom.html_decode_options(),
        )
    };
    let mut url = request.url.clone();
    let requested_fragment = request.url.split_once('#').map(|(_, f)| f.to_owned());
    let plain_get = request.method == "GET"
        && request.body.is_none()
        && request.headers.is_empty()
        && request.cache == "default"
        && request.redirect == "follow"
        && request.integrity.is_empty()
        && request.referrer.is_empty()
        && request.referrer_policy.is_empty()
        && ((request.mode == "navigate" && request.credentials == "include")
            || (request.mode == "cors" && request.credentials == "same-origin"));
    let parsed_url = url::Url::parse(&url).ok();
    let blank = plain_get
        && parsed_url.as_ref().is_some_and(|url| url.scheme() == "about" && url.path() == "blank");
    let http_navigation = plain_get
        && parsed_url.as_ref().is_some_and(|url| matches!(url.scheme(), "http" | "https"));
    let typed_response = eager_frame_owner.filter(|_| http_navigation).and_then(|owner| {
        let (fetcher, request) = {
            let owner = owner.borrow();
            let fetcher = owner.fetch.clone()?;
            let request = iframe_navigation_request(&owner, &url, &referrer_policy);
            (fetcher, request)
        };
        fetcher.fetch_iframe(request)
    });
    let typed_document = typed_response.is_some();
    // An unsupported typed fetch falls through to the existing loaders. A
    // claimed failure stays on the typed route and ends the navigation below.
    let response = typed_response.or_else(|| {
        (plain_get && !blank)
            .then(|| loader.as_ref().and_then(|loader| loader.load_document(&url)))
            .flatten()
    });
    let mut encoding = DocumentEncoding::default();
    let mut response_headers = Vec::new();
    let source = if blank {
        Some(String::new())
    } else if let Some(source) = (plain_get && response.is_none())
        .then(|| loader.as_ref().and_then(|loader| loader.load(&url)))
        .flatten()
    {
        Some(source)
    } else {
        let response = if let Some(response) = response {
            response
        } else {
            let Some(fetcher) = seams.fetch.as_ref() else {
                return Ok(());
            };
            // No agent or document borrow survives the host's blocking call.
            fetcher.fetch_blocking(request)
        };
        if response.network_error
            || matches!(response.status, 204 | 205)
            || matches!(
                response.response_type.as_str(),
                "opaque" | "opaqueredirect" | "error"
            )
        {
            return Ok(());
        }
        if !response.url.is_empty() {
            url = response.url;
            if !url.contains('#') {
                if let Some(fragment) = requested_fragment.as_ref() {
                    url.push('#');
                    url.push_str(fragment);
                }
            }
        }
        let mut options = decode_options;
        let opaque = agent
            .borrow()
            .frames
            .tree
            .as_ref()
            .and_then(|t| t.get(context))
            .is_some_and(|c| c.sandbox().contains(SandboxFlags::ORIGIN));
        options.same_origin_parent_encoding =
            container.and_then(|(parent, _)| eligible_parent_encoding(agent, parent, &url, opaque));
        let decoded = decode_html_document(
            &response.body,
            response
                .headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
                .map(|(_, v)| v.as_str()),
            options,
        );
        encoding = decoded.encoding;
        if typed_document {
            response_headers = response.headers;
        }
        Some(decoded.source)
    };
    if let Some(traversal) = &history_traversal {
        let a = agent.borrow();
        let valid = a.frames.tree.as_ref()
            .and_then(|tree| tree.get(context))
            .is_some_and(|context| traversal.matches(context.history()));
        if !valid { return Ok(()); }
    }
    let unload_group = notify_navigation_unload::<E>(cx, agent, target);
    // This is the last fallible preparation step before history selection and
    // teardown. A callback above may have changed the target; validate again
    // after preserving the outgoing reflectors.
    // A top-level navigation reuses the outgoing host cell and leaves no
    // surviving realm to reach the old document, so only a child's is kept.
    let custody =
        crate::dom::adoption::preserve_reflectors::<E>(cx, agent, &unload_group, !top_level)?;
    // The new document's origin, and the history join. HTML's initial
    // `about:blank` replaces; everything else obeys the caller.
    {
        let mut a = agent.borrow_mut();
        if let Some(tree) = a.frames.tree.as_mut() {
            // Host loading may have run arbitrary callbacks. A later history
            // write or traversal invalidates this queued target before it can
            // change the selected entry or unload the visible document.
            if let Some(traversal) = &history_traversal {
                let valid = tree.get(context)
                    .is_some_and(|context| traversal.matches(context.history()));
                if !valid { return Ok(()); }
            }
            let sandboxed_source = frame_source && tree.get(context).is_some_and(|context| {
                context.sandbox().contains(SandboxFlags::ORIGIN)
            });
            let origin = if sandboxed_source {
                tree.mint_opaque_origin()
            } else if blank {
                tree.get(context)
                    .map(|context| context.document().origin.clone())
                    .unwrap_or_else(|| tree.mint_opaque_origin())
            } else {
                tree.mint_origin(&url)
            };
            if let Some(context) = tree.get_mut(context) {
                let document = ActiveDocument {
                    url: url.clone(),
                    origin,
                    initial_about_blank: false,
                };
                if let Some(traversal) = history_traversal {
                    if !context.history_mut().select_if_unchanged(
                        traversal.target_index, traversal.generation,
                    ) {
                        return Ok(());
                    }
                    context.activate_traversed_document(document);
                } else {
                    context.navigate_with(document, replace);
                }
            }
        }
    }
    let discard = release_navigation_realms::<E>(cx, agent, target, unload_group, custody);
    let plan = DocumentPlan {
        encoding,
        decode_options,
        container,
        // The top-level document's `HostState` cell is the one `Runtime::host()`
        // hands out, so it is written into rather than replaced.
        reuse_host: top_level.then(|| outgoing.clone()),
        context,
        key: Some(key),
        about_base_url: url::Url::parse(&url)
            .ok()
            .filter(|url| url.scheme() == "about" && matches!(url.path(), "blank" | "srcdoc"))
            .and(about_base_url),
        document_url: url,
        source,
        scripts,
        lazy: false,
        initial_blank: false,
        referrer_policy,
        response_headers,
        viewport_size,
        seams,
    };
    // Realm installation remains outside the history transaction: it can fail
    // after the outgoing realm has been released, and this lifecycle cannot
    // restore that realm. Do not claim rollback for that failure boundary.
    let opened = open_document_realm::<E>(cx, agent, plan);
    // Only now: the context has a Window again, and the proxy points at it.
    for realm in discard {
        let _ = E::discard_realm_from_call(cx, realm);
    }
    match opened {
        Ok(_) => Ok(()),
        Err(error) => Err(cx.error(&error.to_string())),
    }
}

/// Drains whatever `navigate` queued. Installed in every realm because any
/// realm can be the one that asked.
struct RunNavigations;
impl<E: ScriptEngine> NativeFn<E> for RunNavigations {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        loop {
            let Some(navigation) = agent.borrow_mut().frames.pending_navigations.pop() else {
                return Ok(cx.undefined());
            };
            perform_navigation::<E>(cx, &agent, navigation)?;
        }
    }
}

/// `__navigate(url, mode)` - the realm's own `location.href = `, `assign`,
/// `replace` and `reload`, from the document that owns the location.
struct Navigate;
impl<E: ScriptEngine> NativeFn<E> for Navigate {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let url = cx.arg(0);
        let url = cx.value_to_string(&url)?;
        let mode = cx.arg(1);
        let mode = cx.value_to_string(&mode)?;
        let realm = cx.current_realm();
        navigate_context::<E>(cx, realm, realm, &url, mode == "replace")
    }
}

/// `__navigateFrame(ref, url)` - a connected `<iframe>` whose `src` changed.
/// HTML navigates the element's *existing* nested browsing context rather than
/// creating one, which is what keeps `contentWindow` the same object across a
/// `src` assignment.
struct NavigateFrame;
impl<E: ScriptEngine> NativeFn<E> for NavigateFrame {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let Some(node) = cx.owned_node(&value)? else {
            return Ok(cx.undefined());
        };
        let owner = node.id();
        drop(node);
        let url = cx.arg(1);
        let url = cx.value_to_string(&url)?;
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        let frame = {
            let a = agent.borrow();
            a.frames.realm_for_owner(owner).and_then(|target| {
                a.frames.records.get(&target).map(|record| (record.parent, target))
            })
        };
        let Some((parent, target)) = frame else {
            return Ok(cx.undefined());
        };
        queue_navigation::<E>(
            cx, parent, target, navigation_get(&url), false, NavigationSource::FrameSource, None,
        )
    }
}

pub(crate) fn install_frame_surface<E: ScriptEngine>(
    surface: &mut Surface<'_, '_, E>,
) -> Result<(), SurfaceError<E::Error>> {
    surface.set_function::<FrameWindow>("__frameWindow", 1)?;
    surface.set_function::<LoadFrameDocument>("__loadFrameDocument", 0)?;
    surface.set_function::<CompleteDetachedFrameLoad>("__completeDetachedFrameLoad", 0)?;
    surface.set_function::<LoadTopDocument>("__loadTopDocument", 0)?;
    surface.set_function::<DiscardFrame>("__discardFrame", 1)?;
    surface.set_function::<RunFrameTeardown>("__runFrameTeardown", 0)?;
    surface.set_function::<LiveFrameCount>("__liveFrameCount", 0)?;
    surface.set_function::<WindowRelation>("__windowRelation", 1)?;
    surface.set_function::<WindowProperty>("__windowProperty", 2)?;
    surface.set_function::<WindowProxyHost>("__windowProxyHost", 5)?;
    surface.set_function::<RunNavigations>("__runNavigations", 0)?;
    surface.set_function::<Navigate>("__navigate", 2)?;
    surface.set_function::<NavigateFrame>("__navigateFrame", 2)?;
    surface.set_function::<PostMessage>("__realmPostMessage", 2)?;
    surface.set_function::<PostToWindow>("__postToWindow", 4)?;
    surface.eval(include_str!("frames.js"))?;
    Ok(())
}

#[cfg(test)]
#[path = "frames_navigation_tests.rs"]
mod navigation_requests_unit;

/// Compare actual browsing-context origins, including opaque parent contexts.
fn eligible_parent_encoding(
    agent: &Rc<RefCell<crate::AgentState>>,
    parent: RealmId,
    url: &str,
    opaque: bool,
) -> Option<&'static genet_scripted_dom::form_encoding::Encoding> {
    if opaque {
        return None;
    }
    let mut a = agent.borrow_mut();
    let top_url = a
        .hosts
        .get(&a.frames.top_realm())
        .and_then(|h| h.borrow().base_url.clone())
        .unwrap_or_else(|| "about:blank".into());
    a.frames.initialize(&top_url);
    let context = *a.frames.contexts.get(&parent)?;
    let tree = a.frames.tree.as_mut()?;
    let child_origin = tree.mint_origin(url);
    if !tree
        .get(context)?
        .document()
        .origin
        .is_same_origin(&child_origin)
    {
        return None;
    }
    let host = a.hosts.get(&parent)?.borrow();
    host.dom
        .document_encoding(host.dom.document())
        .map(|e| e.encoding)
}
