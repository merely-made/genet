use crate::OwnerResolvedCx as _;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use browsing_context_api::{
    ActiveDocument, BrowsingContextId, BrowsingContextTree, FrameAttributes, HistoryEntry,
    Origin, SandboxFlags, SessionHistory,
};
use genet_host_api::{Asker, Destination};
use genet_scripted_dom::document_format::DocumentFormat;
use genet_scripted_dom::html_encoding::{
    DocumentEncoding, HtmlDecodeOptions, decode_html_document,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::{
    CallCx, HostData, MAIN_REALM, NativeFn, RealmError, RealmId, ScriptEngine,
};

use crate::checkpoint::EventTask;
use crate::dom::markup_insertion::load_source;
use crate::modules::{Loader, Page};
use crate::{HostState, SharedHost, Surface, SurfaceError, document_load};

#[derive(Default)]
pub(crate) struct FrameState {
    pub(crate) tree: Option<BrowsingContextTree>,
    bare_histories: BTreeMap<RealmId, SessionHistory>,
    top_realm: RealmId,
    contexts: BTreeMap<RealmId, BrowsingContextId>,
    detached_documents: std::collections::BTreeSet<RealmId>,
    records: BTreeMap<RealmId, FrameRecord>,
    detached_relations: BTreeMap<RealmId, FrameRecord>,
    pending_teardown: Vec<Vec<(RealmId, Option<BrowsingContextId>)>>,
    pending_top_load: BTreeMap<RealmId, (String, bool)>,
    windows: windows::Windows,
    routes: windows::remote::Routes,
    context_keys: BTreeMap<RealmId, ContextKey>,
    context_realms: BTreeMap<ContextKey, RealmId>,
    window_proxies: BTreeMap<ContextKey, HostData>,
    pending_navigations: Vec<PendingNavigation>,
    last_origins: BTreeMap<RealmId, String>,
    ancestor_origins: BTreeMap<RealmId, Vec<Option<browsing_context_api::Origin>>>,
    top_asker: Asker,
    link_asker: Option<Asker>,
}

pub(crate) struct PendingNavigation {
    self_navigation: bool,
    target: RealmId,
    request: crate::FetchRequest,
    replace: bool,
    history_traversal: Option<HistoryTraversal>,
    referrer_policy: String,
    about_base_url: Option<String>,
    source_form: Option<(RealmId, NodeId)>,
    frame_source: bool,
}

pub(crate) struct HistoryTraversal {
    source_index: usize,
    target_index: usize,
    generation: u64,
    target_url: String,
    target_document: u64,
    asker: Asker,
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
            asker: entry.asker.clone(),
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

pub(crate) type ContextKey = RealmId;

struct FrameRecord {
    parent: RealmId,
    owner: NodeId,
    source: Option<String>,
    scripts: bool,
    lazy: bool,
    load_started: bool,
    loaded: bool,
}

mod asker;
mod embedding;
pub(crate) mod windows;

use asker::NavigationSource;
pub(crate) use asker::{follow_link, hand_link_to_host, name_asker};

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
            && self.same_origin(realm, self.root_of(realm))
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
            && self.is_live(realm)
    }

    pub(crate) fn document_is_detached(&self, realm: RealmId) -> bool {
        self.detached_documents.contains(&realm)
    }

    pub(crate) fn has_frames(&self) -> bool {
        !self.records.is_empty()
    }

    pub(crate) fn top_realm(&self) -> RealmId {
        self.top_realm
    }

    pub(crate) fn set_top_realm(&mut self, realm: RealmId) {
        self.top_realm = realm;
    }

    pub(crate) fn any_loading_in(&self, parent: RealmId) -> bool {
        self.records
            .values()
            .any(|record| record.parent == parent && !record.lazy && !record.loaded)
    }

    pub(crate) fn mark_loaded(&mut self, realm: RealmId) -> Option<(RealmId, NodeId)> {
        let record = self.records.get_mut(&realm)?;
        record.loaded = true;
        Some((record.parent, record.owner))
    }

    fn initialize(&mut self, url: &str) {
        if self.tree.is_none() {
            let mut tree = BrowsingContextTree::new(url);
            if let Some(mut history) = self.bare_histories.remove(&self.top_realm) {
                history.current_mut().url = url.to_owned();
                let top = tree.top();
                *tree.get_mut(top).expect("top context").history_mut() = history;
            }
            let top = tree.top();
            let context = tree.get_mut(top).expect("top context");
            context.set_asker(self.top_asker.clone());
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
            _ => {
                let from = self.origin(from);
                from == self.origin(to) && from != "null"
            },
        }
    }

    fn realm_for_owner(&self, owner: NodeId) -> Option<RealmId> {
        self.records
            .iter()
            .find_map(|(&realm, record)| (record.owner == owner).then_some(realm))
    }

    /// The document that a frame element shows now.
    pub(crate) fn shown_by(&self, owner: NodeId) -> Option<RealmId> {
        self.realm_for_owner(owner)
            .filter(|&realm| self.document_is_active(realm))
    }

    fn relation_record(&self, realm: RealmId) -> Option<&FrameRecord> {
        self.records
            .get(&realm)
            .or_else(|| self.detached_relations.get(&realm))
    }

    fn window_open(&self, realm: RealmId) -> bool {
        self.is_live(realm) && !self.windows.closing.contains(&realm)
    }

    fn is_live(&self, realm: RealmId) -> bool {
        self.records.contains_key(&realm) || realm == self.top_realm() || self.opened(realm)
    }

    pub(crate) fn holds_context(&self, owner: NodeId) -> bool {
        self.realm_for_owner(owner).is_some()
    }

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

    fn detach_subtree(&mut self, root: RealmId) -> bool {
        if !self.records.contains_key(&root) && !self.opened(root) {
            return false;
        }
        self.detach_document_tree(root, None);
        true
    }

    fn detach_document_tree(&mut self, root: RealmId, keep: Option<BrowsingContextId>) {
        let detached = self.realm_tree(root)
            .into_iter()
            .map(|realm| {
                if let Some(record) = self.records.remove(&realm) {
                    self.detached_relations.insert(realm, record);
                }
                self.ancestor_origins.remove(&realm);
                self.detached_documents.insert(realm);
                (realm, self.contexts.remove(&realm).filter(|id| Some(*id) != keep))
            })
            .collect();
        self.pending_teardown.push(detached);
    }

    pub(crate) fn bind_context(&mut self, realm: RealmId, key: ContextKey) {
        self.context_keys.insert(realm, key);
        self.context_realms.insert(key, realm);
        let origin = self.origin(realm);
        self.last_origins.insert(realm, origin);
    }

    fn context_key(&mut self, realm: RealmId) -> ContextKey {
        if let Some(&key) = self.context_keys.get(&realm) {
            return key;
        }
        self.bind_context(realm, realm);
        realm
    }

    pub(crate) fn set_window_proxy(&mut self, key: ContextKey, control: HostData) {
        self.window_proxies.insert(key, control);
    }

    fn drop_window_proxy(&mut self, realm: RealmId) {
        if let Some(&key) = self.context_keys.get(&realm) {
            if self.context_realms.get(&key) == Some(&realm) {
                self.window_proxies.remove(&key);
            }
        }
    }

    fn window_proxy_control(&self, key: ContextKey) -> Option<HostData> {
        self.window_proxies.get(&key).cloned()
    }

    fn release_context(&mut self, realm: RealmId) {
        self.bare_histories.remove(&realm);
        if let Some(key) = self.context_keys.remove(&realm) {
            if self.context_realms.get(&key) == Some(&realm) {
                self.context_realms.remove(&key);
            }
        }
    }

    fn origin(&self, realm: RealmId) -> String {
        self.environment_origin(realm)
            .unwrap_or_else(|| "null".into())
    }

    pub(crate) fn environment_origin(&self, realm: RealmId) -> Option<String> {
        if self.tree.is_none() && !self.document_is_detached(realm) {
            return None;
        }
        self.origin_in_tree(realm)
            .map(Origin::serialize)
            .or_else(|| self.last_origins.get(&realm).cloned())
    }

    fn origin_in_tree(&self, realm: RealmId) -> Option<&Origin> {
        let context = self.tree.as_ref()?.get(self.context_of(realm)?)?;
        Some(&context.document().origin)
    }

    pub(crate) fn document_origin(&mut self, realm: RealmId, url: &str) -> Option<Origin> {
        if realm == self.top_realm {
            self.initialize(url);
        }
        self.origin_in_tree(realm).cloned()
    }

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

pub(crate) fn owner_expression(owner: NodeId) -> String {
    format!("__frameElementById({})", crate::js_str(&owner.raw().to_string()))
}

pub(crate) fn dispatch_user_agent_event_in_realm<E: ScriptEngine>(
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

fn queue_frame_step<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    realm: RealmId,
    step: &str,
) -> Result<(), E::Error> {
    let hook = agent
        .borrow()
        .task_hooks
        .get(&(realm, "__queueFrameStep"))
        .cloned();
    let Some(hook) = hook.as_ref().and_then(|hook| hook.downcast_ref::<E::Value>()) else {
        return Err(cx.error("frame task hook is unavailable"));
    };
    let step = cx.make_string(step)?;
    invoke::<E>(cx, hook, &[step]).map(drop)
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
    let _ = viewer;
    let key = agent.borrow_mut().frames.context_key(target);
    match window_proxy::<E>(cx, key) {
        Ok(value) => Ok(value),
        Err(error) => failure::<E>(cx, error),
    }
}

fn proxy_control<E: ScriptEngine>(cx: &E::CallCx<'_>, key: ContextKey) -> Option<HostData> {
    let host = host::<E>(cx)?;
    let agent = host.borrow().agent.upgrade()?;
    let control = agent.borrow().frames.window_proxy_control(key);
    control
}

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
    if agent.borrow().frames.routes.contains(target) {
        return windows::remote::post::<E>(cx, &agent, source, target, offset, requested);
    }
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
    pub fn set_child_host_initializer(
        &mut self,
        initializer: impl Fn(RealmId, &SharedHost) + 'static,
    ) {
        self.agent.borrow_mut().child_host_initializer = Some(Rc::new(initializer));
    }

    pub fn set_top_level_navigation_policy(&mut self, policy: impl Fn(&str) -> bool + 'static) {
        self.agent.borrow_mut().top_level_navigation_policy = Some(Rc::new(policy));
    }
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
        let custody = crate::dom::adoption::preserve_reflectors::<E>(cx, agent, &retiring, true)?;
        for (realm, context) in group.iter().rev() {
            agent.borrow_mut().frames.detached_relations.remove(realm);
            let _ = realm_eval::<E>(cx, *realm, "__discardBrowsingContext()");
            if let Some(cancel) = cancel
                .as_ref()
                .and_then(|value| value.downcast_ref::<E::Value>())
            {
                let id = cx.make_string(&realm.to_string())?;
                let _ = invoke::<E>(cx, cancel, &[id]);
            }
            crate::webrtc::discard_from_call::<E>(cx, agent, *realm);
            windows::remote::retire::<E>(cx, agent, *realm);
            {
                let mut a = agent.borrow_mut();
                crate::modules::abandon(&mut a, *realm);
                a.frames.drop_window_proxy(*realm);
                a.frames.release_context(*realm);
                a.dom_adoption.remove_realm(*realm);
                crate::dom::retained::retire(&mut a, *realm, &custody);
                a.task_hooks.retain(|(owner, _), _| owner != realm);
                a.opaque_roots.remove(realm);
                a.fetch_realms.retain(|_, owner| owner != realm);
            }
            if let Some(context) = *context {
                let mut a = agent.borrow_mut();
                a.frames.pending_top_load.remove(realm);
                if let Some(id) = a.frames.retire_window(context) {
                    a.page_storage.areas().close_window(id);
                }
                if let Some(tree) = a.frames.tree.as_mut() {
                    tree.discard(context);
                }
            }
            let _ = E::discard_realm_from_call(cx, *realm);
        }
    }
}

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
        document_load::reconsider(&agent, container);
        queue_frame_step::<E>(cx, &agent, container, "teardown")?;
        Ok(cx.undefined())
    }
}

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

struct LiveFrameCount;
impl<E: ScriptEngine> NativeFn<E> for LiveFrameCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let count = host::<E>(cx)
            .and_then(|h| h.borrow().agent.upgrade())
            .map(|agent| agent.borrow().frames.records.len())
            .unwrap_or(0);
        cx.make_string(&count.to_string())
    }
}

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
    realm: RealmId,
    url: &str,
    referrer_policy: &str,
) -> crate::FetchRequest {
    let mut request = navigation_get(url);
    request.destination = Destination::Iframe;
    request.referrer_policy = referrer_policy.to_owned();
    name_asker(host, realm, &mut request);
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
                h.dom.html_decode_options(),
            )
        };
        let repeats = source.is_none() && agent.borrow().is_open_above(parent, &url);
        if repeats {
            url = "about:blank".into();
        }
        let lazy = attrs
            .loading
            .as_deref()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));
        let initial_blank = source.is_none()
            && url::Url::parse(&url)
                .is_ok_and(|url| url.scheme() == "about" && url.path() == "blank");
        let lazy = lazy && !initial_blank;
        let referrer_policy = iframe_referrer_policy(&agent.borrow(), parent, node);
        let mut encoding = DocumentEncoding::default();
        let mut format = DocumentFormat::default();
        let mut response_headers = Vec::new();
        let request =
            iframe_navigation_request(&parent_host.borrow(), parent, &url, &referrer_policy);
        let asker = Asker::of(&request);
        let mut shown_referrer = None;
        let source = if source.is_some() || lazy {
            source
        } else if initial_blank {
            Some(String::new())
        } else if let Some(response) = fetch
            .as_ref()
            .and_then(|handler| handler.fetch_document(request))
            .map(|answer| {
                shown_referrer = answer.referrer;
                answer.outcome
            })
            .or_else(|| {
                loader
                    .as_ref()
                    .and_then(|loader| loader.load_document(&url))
            })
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
                format = decoded.format;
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
                    asker: asker.clone(),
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
        let document_referrer = if lazy || initial_blank {
            crate::request_client::asker(&parent_host.borrow(), parent).1
        } else {
            shown_referrer.unwrap_or_else(|| asker.document_referrer(&url))
        };
        let plan = DocumentPlan {
            document_referrer,
            encoding,
            format,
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
                secure_context: parent_host.borrow().secure_context,
            },
        };
        match open_document_realm::<E>(cx, &agent, plan) {
            Ok(realm) => {
                if initial_blank && !repeats {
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

struct HostSeams {
    fetch: Option<Rc<dyn crate::fetch::FetchHandler>>,
    script_loader: Option<Rc<dyn crate::ScriptResourceLoader>>,
    websocket: Option<Rc<dyn crate::WebSocketHandler>>,
    webrtc_factory: Option<Rc<dyn crate::WebRtcFactory>>,
    worker_wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    secure_context: crate::secure_context::SecureContext,
}

struct DocumentPlan {
    document_referrer: String,
    encoding: DocumentEncoding,
    format: DocumentFormat,
    decode_options: HtmlDecodeOptions,
    container: Option<(RealmId, NodeId)>,
    reuse_host: Option<SharedHost>,
    context: BrowsingContextId,
    key: Option<ContextKey>,
    document_url: String,
    about_base_url: Option<String>,
    source: Option<String>,
    scripts: bool,
    lazy: bool,
    initial_blank: bool,
    referrer_policy: String,
    response_headers: Vec<(String, String)>,
    viewport_size: (f32, f32),
    seams: HostSeams,
}

fn open_document_realm<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    plan: DocumentPlan,
) -> Result<RealmId, RealmError> {
    let DocumentPlan {
        document_referrer,
        encoding,
        format,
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
    let parent_secure = container.as_ref().and_then(|(realm, _)| {
        agent.borrow().hosts.get(realm).map(|host| host.borrow().secure_context)
    });
    let own_policy =
        crate::policy::early_referrer_policy(&response_headers, source.as_deref().unwrap_or(""));
    let about_parent = matches!(document_url.as_str(), "about:blank" | "about:srcdoc")
        .then(|| {
            let (realm, _) = container.as_ref()?;
            agent.borrow().hosts.get(realm).cloned()
        })
        .flatten();
    let is_srcdoc = document_url == "about:srcdoc";
    let (about_asks_as, srcdoc_embedder, early_referrer_policy, inherited_body_load_policy) =
        match &about_parent {
            Some(parent) => {
                let parent = parent.borrow();
                let shown = parent.shown_address().filter(|_| is_srcdoc);
                (
                    parent.asks_as().map(str::to_owned),
                    shown.map(str::to_owned),
                    if own_policy.is_empty() {
                        crate::policy::document_policy(&parent).referrer_policy
                    } else {
                        own_policy.to_owned()
                    },
                    crate::dom::body_load::policy_blocks_body_load(&parent),
                )
            },
            None => (None, None, own_policy.to_owned(), false),
        };
    let secure_context =
        crate::secure_context::for_document(&document_url, parent_secure, seams.secure_context);
    let mut fresh = HostState {
        dom: ScriptedDom::from_serialized_document(
            "<!doctype html><html><head></head><body></body></html>",
        ),
        base_url: Some(document_url),
        document_referrer,
        about_base_url,
        document_response_headers: response_headers,
        early_referrer_policy,
        about_asks_as,
        srcdoc_embedder,
        fetch: seams.fetch,
        script_loader: seams.script_loader,
        websocket: seams.websocket,
        webrtc_factory: seams.webrtc_factory,
        worker_wake: seams.worker_wake,
        agent: Rc::downgrade(agent),
        viewport_size,
        worker_spawn: Some(crate::worker::worker_main::<E> as fn(_)),
        secure_context,
        ..HostState::default()
    };
    if let Some(root) = agent.borrow().hosts.get(&MAIN_REALM) {
        let root = root.borrow();
        fresh.worker_policy = root.worker_policy;
        #[cfg(not(target_arch = "wasm32"))]
        { fresh.worker_process_launcher = root.worker_process_launcher.clone(); }
    }
    let document = fresh.dom.document();
    fresh.markup.body_load_scripting_disabled = !scripts;
    fresh.markup.body_load_inline_blocked = inherited_body_load_policy;
    fresh.dom.set_document_encoding(document, encoding);
    fresh.dom.set_document_format(document, format);
    fresh.dom.set_html_decode_options(decode_options);
    if initial_blank {
        fresh.markup.ready_state = crate::ReadyState::Complete;
    }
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
                            loaded: initial_blank,
                        },
                    );
                },
                None => {
                    if !a.frames.opened(realm) {
                        a.frames.set_top_realm(realm);
                    }
                    if let Some(source) = source {
                        a.frames.pending_top_load.insert(realm, (source, scripts));
                    }
                },
            }
            a.frames.bind_context(realm, key.unwrap_or(realm));
        }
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
                E::eval_from_call(child, crate::WASM_PAGE_BOOTSTRAP)?;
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
        bind_window_proxy_hooks_from_call::<E>(child, context_key)?;
        if !lazy && !initial_blank {
            let step = match container {
                Some(_) => "loadFrame",
                None => "loadTop",
            };
            queue_frame_step::<E>(child, agent, realm, step)
                .map_err(|_| RealmError::Refused("the frame's load was not queued"))?;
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
        let parent_host = agent.borrow().hosts.get(&parent).cloned();
        let connected = parent_host.is_some_and(|host| host.borrow_mut().is_connected_node(owner));
        let _task = EventTask::enter(&agent);
        if connected {
            let page = Page {
                agent: agent.clone(),
                host: h,
                realm,
            };
            let source = source.unwrap_or_default();
            load_source(&mut Loader::<E>::new(cx, page), &source, scripts);
        } else {
            agent.borrow_mut().frames.mark_loaded(realm);
            document_load::finish::<E>(cx, &agent, parent);
        }
        Ok(cx.undefined())
    }
}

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
        let Some((source, scripts)) = agent.borrow_mut().frames.pending_top_load.remove(&realm) else {
            return Ok(cx.undefined());
        };
        let page = Page {
            agent: agent.clone(),
            host: h,
            realm,
        };
        let _task = EventTask::enter(&agent);
        load_source(&mut Loader::<E>::new(cx, page), &source, scripts);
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
        if key == "closed" {
            let live = agent.borrow().frames.window_open(realm);
            return eval::<E>(cx, if live { "false" } else { "true" });
        }
        if key == "frameElement" {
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
            return realm_eval::<E>(cx, parent, &owner_expression(owner));
        }
        let relation = agent
            .borrow()
            .frames
            .relation_record(realm)
            .map(|r| (r.parent, r.owner));
        let parent = relation.map(|r| r.0).unwrap_or(realm);
        if key == "opener" {
            let opener = agent.borrow().frames.opener(realm);
            return match opener {
                Some(id) => view::<E>(cx, id),
                None => Ok(cx.make_null()),
            };
        }
        if matches!(key.as_str(), "name" | "rename" | "disown" | "popup") {
            let value = if key == "rename" {
                let arg = cx.arg(1);
                Some(cx.value_to_string(&arg)?)
            } else {
                None
            };
            let mut a = agent.borrow_mut();
            let frames = &mut a.frames;
            if frames.tree.is_none() {
                let base = h.borrow().base_url.clone().unwrap_or_else(|| "about:blank".into());
                frames.initialize(&base);
            }
            let Some(id) = frames.context_of(realm) else {
                return cx.make_string("");
            };
            let tree = frames.tree.as_mut().expect("initialized");
            if key == "popup" {
                return cx.make_string(if tree.is_popup(id) { "1" } else { "0" });
            }
            if key == "disown" {
                tree.disown(id);
                return Ok(cx.undefined());
            }
            let context = tree.get_mut(id).expect("live window");
            if let Some(name) = value {
                context.set_name(name);
            }
            return cx.make_string(context.name());
        }
        let top_realm = agent.borrow().frames.root_of(realm);
        view::<E>(cx, if key == "top" { top_realm } else { parent })
    }
}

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
        let (parent, top) = {
            let a = agent.borrow();
            (
                a.frames.relation_record(target).map(|r| r.parent),
                a.frames.root_of(target),
            )
        };
        let Some(parent) = parent.or((target == top).then_some(top)) else {
            return Ok(cx.make_null());
        };
        let to = if key == "top" { top } else { parent };
        return view_from::<E>(cx, viewer, to);
    }
    if key == "opener" {
        let opener = agent.borrow().frames.opener(target);
        return match opener {
            Some(id) => view_from::<E>(cx, viewer, id),
            None => Ok(cx.make_null()),
        };
    }
    if key == "closed" {
        let live = agent.borrow().frames.window_open(target);
        return eval::<E>(cx, if live { "false" } else { "true" });
    }
    if key == "length" {
        let n = agent.borrow().frames.child_count(target);
        return eval::<E>(cx, &n.to_string());
    }
    if let Ok(index) = key.parse::<usize>() {
        if agent.borrow().frames.routes.contains(target) {
            return windows::remote::tree::child::<E>(cx, viewer, target, key);
        }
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

struct NamedFrame;
impl<E: ScriptEngine> NativeFn<E> for NamedFrame {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let key = cx.arg(0);
        let key = cx.value_to_string(&key)?;
        let realm = cx.current_realm();
        let named = named_child::<E>(cx, realm, &key).filter(|child| {
            host::<E>(cx)
                .and_then(|host| host.borrow().agent.upgrade())
                .is_some_and(|agent| agent.borrow().frames.same_origin(realm, *child))
        });
        match named {
            Some(child) => view_from::<E>(cx, realm, child),
            None => Ok(cx.undefined()),
        }
    }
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
                let property = cx.arg(3);
                let property = cx.value_to_string(&property)?;
                let same = host::<E>(cx)
                    .and_then(|h| h.borrow().agent.upgrade())
                    .map(|agent| {
                        let a = agent.borrow();
                        windows::reports::property(&a, from, target, &property);
                        a.frames.same_origin(from, target)
                    })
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
                if host::<E>(cx).and_then(|h| h.borrow().agent.upgrade())
                    .is_some_and(|a| a.borrow().frames.routes.contains(target)) {
                    return windows::remote::tree::child::<E>(cx, from, target, &key);
                }
                match named_child::<E>(cx, target, &key) {
                    Some(child) => view_from::<E>(cx, from, child),
                    None => Ok(cx.make_null()),
                }
            },
            "close" => {
                let target = realm_arg(cx, 1)?;
                let from = realm_arg(cx, 2)?;
                windows::close::<E>(cx, from, target)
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
        tree.find_target(source, name, |id| {
            frames.realm_of(id).is_some_and(|realm| frames.window_open(realm))
        })?
    };
    let sandbox = tree.get(source)?.sandbox();
    if target != source
        && tree.get(target)?.parent().is_some()
        && sandbox.contains(SandboxFlags::NAVIGATION)
    {
        let mut ancestor = tree.get(target)?.parent();
        while ancestor.is_some_and(|id| id != source) {
            ancestor = ancestor.and_then(|id| tree.get(id)?.parent());
        }
        if ancestor != Some(source) {
            return None;
        }
    }
    if target != source
        && tree.get(target)?.parent().is_none()
        && sandbox.contains(SandboxFlags::TOP_NAVIGATION)
    {
        return None;
    }
    frames
        .contexts
        .iter()
        .find_map(|(&realm, &context)| (context == target).then_some(realm))
}

pub(crate) fn navigate_history_entry<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    url: &str,
    traversal: HistoryTraversal,
) -> Result<E::Value, E::Error> {
    let source = NavigationSource::Revisit(traversal.asker.clone());
    queue_navigation::<E>(
        cx,
        realm,
        realm,
        navigation_get(url),
        true,
        source,
        Some(traversal),
    )
}

fn without_fragment(url: &str) -> &str {
    match url.find('#') {
        Some(index) => &url[..index],
        None => url,
    }
}

const NO_DOCUMENT_URL: &str = "about:blank";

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
        mode: "navigate".into(),
        credentials: "include".into(),
        ..crate::FetchRequest::plain_get(url)
    }
}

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

fn queue_navigation<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>, from: RealmId, target: RealmId,
    mut request: crate::FetchRequest, replace: bool, source: NavigationSource,
    history_traversal: Option<HistoryTraversal>,
) -> Result<E::Value, E::Error> {
    let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return Ok(cx.undefined());
    };
    let source_form = source.form();
    let is_revisit = matches!(source, NavigationSource::Revisit(_));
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
    let container = {
        let a = agent.borrow();
        match a.frames.records.get(&target) {
            Some(record) => Some(record.parent),
            None if target == a.frames.top_realm() || a.frames.opened(target) => None,
            None => return Ok(cx.undefined()),
        }
    };
    if frame_source {
        agent.borrow_mut().frames.pending_navigations.retain(|plan| {
            !plan.frame_source || plan.target != target
        });
    }
    let current = target_base.unwrap_or_else(|| NO_DOCUMENT_URL.into());
    let url = crate::fetch::resolve_against(
        Some(source_base.as_deref().unwrap_or(NO_DOCUMENT_URL)),
        &request.url,
    );
    request.url = url.clone();
    if url.len() >= 11 && url[..11].eq_ignore_ascii_case("javascript:") {
        return Ok(cx.undefined());
    }
    if frame_source && agent.borrow().is_open_above(from, &url) {
        return Ok(cx.undefined());
    }
    asker::sign(&agent.borrow(), from, target, &source, &mut request);
    let replace = replace || (url == current && agent.borrow().frames.same_origin(from, target));
    if history_traversal.is_none()
        && !is_revisit
        && source_form.is_none()
        && request.method == "GET"
        && request.body.is_none()
        && url.contains('#')
        && without_fragment(&url) == without_fragment(&current)
    {
        return navigate_fragment::<E>(cx, &agent, target, &url, &current, replace);
    }
    let Some(container) = container else {
        return navigate_top_level::<E>(cx, &agent, target, request, replace, source_base, source_form.map(|id| (from, id)), history_traversal, from == target);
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
            self_navigation: from == target,
        });
    queue_frame_step::<E>(cx, &agent, container, "navigate")?;
    Ok(cx.undefined())
}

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
    let (old, new) = (cx.make_string(current)?, cx.make_string(url)?);
    crate::dom::adoption::call_hook::<E>(cx, target, "hashChange", vec![old, new])?;
    Ok(cx.undefined())
}

fn navigate_top_level<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    target: RealmId,
    request: crate::FetchRequest,
    replace: bool,
    about_base_url: Option<String>,
    source_form: Option<(RealmId, NodeId)>,
    history_traversal: Option<HistoryTraversal>,
    self_navigation: bool,
) -> Result<E::Value, E::Error> {
    let url = &request.url;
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
            self_navigation,
        });
    queue_frame_step::<E>(cx, agent, MAIN_REALM, "navigate")?;
    Ok(cx.undefined())
}

fn notify_navigation_unload<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    root: RealmId,
) -> Vec<RealmId> {
    let group = agent.borrow().frames.realm_tree(root);
    agent.borrow_mut().frames.windows.unloading += 1;
    for realm in &group {
        let _ = crate::dom::adoption::call_hook::<E>(cx, *realm, "leave", Vec::new());
    }
    agent.borrow_mut().frames.windows.unloading -= 1;
    group
}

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
        windows::remote::retire::<E>(cx, agent, *realm);
        let context = {
            let mut a = agent.borrow_mut();
            crate::modules::abandon(&mut a, *realm);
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
        self_navigation,
    } = navigation;
    if agent.borrow().frames.windows.closing.contains(&target) { return Ok(()); }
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
            None if a.frames.opened(target) => {
                let flags = a.frames.tree.as_ref()?.get(context)?.sandbox();
                Some((None, !flags.contains(SandboxFlags::SCRIPTS), context, host))
            },
            None => None,
        }
    })();
    let Some((container, scripts, context, outgoing)) = facts else {
        return Ok(());
    };
    let asking_host = if frame_source {
        let Some((parent, owner)) = container else {
            return Ok(());
        };
        let Some(host) = agent.borrow().hosts.get(&parent).cloned() else {
            return Ok(());
        };
        if iframe_attribute(&host.borrow(), owner, "srcdoc").is_some() {
            return Ok(());
        }
        host
    } else {
        outgoing.clone()
    };
    if let Some(traversal) = &history_traversal {
        let a = agent.borrow();
        let valid = a.frames.tree.as_ref()
            .and_then(|tree| tree.get(context))
            .is_some_and(|context| traversal.matches(context.history()));
        if !valid { return Ok(()); }
    }
    if let Some((realm, _)) = source_form {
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
                secure_context: host.secure_context,
            },
            host.viewport_size,
            host.script_loader.clone(),
            host.dom.html_decode_options(),
        )
    };
    let asker = Asker::of(&request);
    let mut url = request.url.clone();
    let requested_fragment = request.url.split_once('#').map(|(_, f)| f.to_owned());
    let plain_get = source_form.is_none()
        && request.method == "GET"
        && request.body.is_none()
        && request.headers.is_empty()
        && request.cache == "default"
        && request.redirect == "follow"
        && request.integrity.is_empty()
        && ((request.mode == "navigate" && request.credentials == "include")
            || (request.mode == "cors" && request.credentials == "same-origin"));
    let parsed_url = url::Url::parse(&url).ok();
    let blank = plain_get
        && parsed_url
            .as_ref()
            .is_some_and(|url| url.scheme() == "about" && url.path() == "blank");
    let fetcher = asking_host.borrow().fetch.clone();
    let mut shown_referrer = None;
    let typed_response = fetcher
        .filter(|_| asker::is_web(&url))
        .and_then(|fetcher| fetcher.fetch_document(request.clone()))
        .map(|answer| {
            shown_referrer = answer.referrer;
            answer.outcome
        });
    let typed_document = typed_response.is_some();
    let response = typed_response.or_else(|| {
        (plain_get && !blank)
            .then(|| loader.as_ref().and_then(|loader| loader.load_document(&url)))
            .flatten()
    });
    let mut encoding = DocumentEncoding::default();
    let mut format = DocumentFormat::default();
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
        format = decoded.format;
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
    let off_site = !blank && !windows::local_site(&agent.borrow().frames, &url);
    if off_site && top_level {
        let frames = &agent.borrow().frames;
        if frames.routes.guest || frames.opened_roots().any(|root| !frames.routes.contains(root)) {
            return Ok(());
        }
    }
    let referrer = shown_referrer.unwrap_or_else(|| asker.document_referrer(&url));
    let policy = if container.is_none() && !blank {
        windows::reports::enforce(
            &agent.borrow(), target, &url, &response_headers, &referrer, self_navigation,
        )
    } else {
        Default::default()
    };
    let split = policy.switch;
    if policy.network_error {
        if split && !top_level {
            windows::close::<E>(cx, target, target)?;
        }
        return Ok(());
    }
    let remote = {
        let a = agent.borrow();
        let frames = &a.frames;
        let isolated = frames.tree.as_ref().is_some_and(|tree| !tree.same_group(context, tree.top()));
        frames.opened(target) && (off_site || (!blank && (split || isolated)))
    };
    if remote && (!asker::is_web(&url) || !scripts) {
        return Ok(());
    }
    let unload_group = notify_navigation_unload::<E>(cx, agent, target);
    let custody =
        crate::dom::adoption::preserve_reflectors::<E>(cx, agent, &unload_group, !top_level)?;
    {
        let mut a = agent.borrow_mut();
        if let Some(tree) = a.frames.tree.as_mut() {
            if let Some(traversal) = &history_traversal {
                let valid = tree.get(context)
                    .is_some_and(|context| traversal.matches(context.history()));
                if !valid { return Ok(()); }
            }
            if split {
                tree.switch_group(context);
            }
            let sandboxed_source = (frame_source || tree.is_opened(context)) && tree.get(context).is_some_and(|context| {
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
                if context.parent().is_none() && !context.document().origin.is_same_origin(&origin) {
                    context.set_name("");
                }
                let document = ActiveDocument {
                    url: url.clone(),
                    origin,
                    initial_about_blank: false,
                    asker: asker.clone(),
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
    agent.borrow_mut().frames.windows.inherited.remove(&context);
    if split {
        let _ = realm_eval::<E>(cx, target, "__discardBrowsingContext()");
        agent.borrow_mut().frames.drop_window_proxy(target);
    }
    let discard = release_navigation_realms::<E>(cx, agent, target, unload_group, custody);
    let mut source = source;
    let remote_document = remote.then(|| windows::remote::Document {
        source: source.take().unwrap_or_default(),
        url: url.clone(),
        headers: response_headers.clone(),
        referrer: referrer.clone(),
    });
    let plan = DocumentPlan {
        document_referrer: referrer,
        encoding,
        format,
        decode_options,
        container,
        reuse_host: top_level.then(|| outgoing.clone()),
        context,
        key: (!split).then_some(key),
        about_base_url: url::Url::parse(&url)
            .ok()
            .filter(|url| url.scheme() == "about" && matches!(url.path(), "blank" | "srcdoc"))
            .and(about_base_url),
        document_url: url,
        source,
        scripts: scripts && !remote,
        lazy: remote,
        initial_blank: false,
        referrer_policy,
        response_headers,
        viewport_size,
        seams,
    };
    let opened = open_document_realm::<E>(cx, agent, plan);
    for realm in discard {
        let _ = E::discard_realm_from_call(cx, realm);
    }
    match opened {
        Ok(realm) => {
            if let Some(document) = remote_document {
                agent.borrow_mut().frames.routes.attach(realm, document);
            }
            Ok(())
        },
        Err(error) => {
            if let Some((parent, _)) = container {
                document_load::reconsider(agent, parent);
            }
            Err(cx.error(&error.to_string()))
        },
    }
}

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
            let navigation = windows::remote::route_load(&mut agent.borrow_mut().frames, navigation);
            if let Some(navigation) = navigation {
                perform_navigation::<E>(cx, &agent, navigation)?;
            }
        }
    }
}

struct Navigate;
impl<E: ScriptEngine> NativeFn<E> for Navigate {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let url = cx.arg(0);
        let url = cx.value_to_string(&url)?;
        let mode = cx.arg(1);
        let mode = cx.value_to_string(&mode)?;
        let realm = cx.current_realm();
        if mode == "reload" {
            return asker::reload::<E>(cx, realm, &url);
        }
        navigate_context::<E>(cx, realm, realm, &url, mode == "replace")
    }
}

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
    surface.set_function::<windows::Open>("__openWindow", 3)?;
    surface.set_function::<windows::Finalize>("__finishWindowClose", 0)?;
    surface.set_function::<windows::Close>("__closeWindow", 0)?;
    surface.set_function::<FrameWindow>("__frameWindow", 1)?;
    surface.set_function::<LoadFrameDocument>("__loadFrameDocument", 0)?;
    surface.set_function::<LoadTopDocument>("__loadTopDocument", 0)?;
    surface.set_function::<DiscardFrame>("__discardFrame", 1)?;
    surface.set_function::<RunFrameTeardown>("__runFrameTeardown", 0)?;
    surface.set_function::<LiveFrameCount>("__liveFrameCount", 0)?;
    surface.set_function::<WindowRelation>("__windowRelation", 1)?;
    surface.set_function::<NamedFrame>("__namedFrame", 1)?;
    surface.set_function::<WindowProperty>("__windowProperty", 2)?;
    surface.set_function::<WindowProxyHost>("__windowProxyHost", 5)?;
    surface.set_function::<RunNavigations>("__runNavigations", 0)?;
    surface.set_function::<Navigate>("__navigate", 2)?;
    surface.set_function::<NavigateFrame>("__navigateFrame", 2)?;
    surface.set_function::<PostMessage>("__realmPostMessage", 2)?;
    surface.set_function::<PostToWindow>("__postToWindow", 4)?;
    surface.set_function::<windows::remote::Source>("__remoteSource", 1)?;
    surface.set_function::<windows::remote::NavigateOpener>("__navigateOpener", 3)?;
    surface.set_function::<windows::remote::Respond>("__remoteReply", 3)?;
    surface.eval(include_str!("frames.js"))?;
    surface.eval(include_str!("frames/windows/remote.js"))?;
    Ok(())
}

#[cfg(test)]
#[path = "frames_navigation_tests.rs"]
mod navigation_requests_unit;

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
