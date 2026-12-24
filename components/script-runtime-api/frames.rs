use crate::OwnerResolvedCx as _;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use browsing_context_api::{
    ActiveDocument, BrowsingContextId, BrowsingContextTree, FrameAttributes, HistoryEntry,
    Origin, SandboxFlags, SessionHistory,
};
use genet_host_api::Destination;
use genet_scripted_dom::document_format::DocumentFormat;
use genet_scripted_dom::html_encoding::{
    DocumentEncoding, HtmlDecodeOptions, decode_html_document,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::{
    CallCx, HostData, MAIN_REALM, NativeFn, RealmError, RealmId, ScriptEngine,
};

use crate::dom::markup_insertion::{open_stream_begin, stream_push_source};
use crate::{HostState, SharedHost, Surface, SurfaceError};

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
    pending_main_load: bool,
    pending_top_load: Option<(String, bool)>,
    context_keys: BTreeMap<RealmId, ContextKey>,
    context_realms: BTreeMap<ContextKey, RealmId>,
    window_proxies: BTreeMap<ContextKey, HostData>,
    pending_navigations: Vec<PendingNavigation>,
    last_origins: BTreeMap<RealmId, String>,
    ancestor_origins: BTreeMap<RealmId, Vec<Option<browsing_context_api::Origin>>>,
}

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

mod embedding;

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

    pub(crate) fn top_realm(&self) -> RealmId {
        self.top_realm
    }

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

    fn relation_record(&self, realm: RealmId) -> Option<&FrameRecord> {
        self.records
            .get(&realm)
            .or_else(|| self.detached_relations.get(&realm))
    }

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
    queue_frame_step::<E>(cx, agent, completion_realm, "completeDetachedLoad")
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
                if let Some(tree) = agent.borrow_mut().frames.tree.as_mut() {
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
        eval::<E>(cx, &count.to_string())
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
    let policy = crate::policy::document_policy(host);
    let mut request = navigation_get(url);
    request.destination = Destination::Iframe;
    (request.origin, request.referrer) = crate::request_client::asker(host, realm);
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
        let lazy = attrs
            .loading
            .as_deref()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));
        let initial_blank = source.is_none()
            && url::Url::parse(&url)
                .is_ok_and(|url| url.scheme() == "about" && url.path() == "blank");
        let lazy = lazy && !initial_blank;
        let referrer_policy = iframe_referrer_policy(&agent.borrow(), parent, node);
        let top_parent = agent.borrow().frames.top_realm() == parent;
        let mut encoding = DocumentEncoding::default();
        let mut format = DocumentFormat::default();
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
                    iframe_navigation_request(&parent_host.borrow(), parent, &url, &referrer_policy);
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
                worker_resource_wake: resource_wake,
                secure_context: parent_host.borrow().secure_context,
            },
        };
        match open_document_realm::<E>(cx, &agent, plan) {
            Ok(realm) => {
                if initial_blank {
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
    worker_resource_wake: Option<std::sync::Arc<dyn Fn(String) + Send + Sync>>,
    secure_context: crate::secure_context::SecureContext,
}

struct DocumentPlan {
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
                            parsed: initial_blank,
                            loaded: initial_blank,
                        },
                    );
                },
                None => {
                    a.frames.set_top_realm(realm);
                    a.frames.pending_top_load = source.map(|source| (source, scripts));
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

fn fill_document<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    host: &SharedHost,
    source: &str,
    scripts: bool,
) -> Result<(), E::Error> {
    if scripts {
        {
            let host = &mut host.borrow_mut();
            open_stream_begin(host);
            stream_push_source(host, source);
        }
        return eval::<E>(cx, "__finishLoadedMarkup();").map(drop);
    }
    {
        let dom = &mut host.borrow_mut().dom;
        let root = dom.document();
        let parsed = ScriptedDom::from_document_source(source, dom.document_format(root));
        let children: Vec<_> = dom.dom_children(root).collect();
        for child in children {
            dom.remove_child(child);
        }
        crate::dom::clone_into(&parsed, parsed.document(), dom, root);
    }
    eval::<E>(cx, "__rebindDocument();__refreshNamedProperties();").map(drop)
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
        let filled = match source.filter(|source| connected && !source.is_empty()) {
            Some(source) => fill_document::<E>(cx, &h, &source, scripts),
            None => Ok(()),
        };
        let still_live = {
            let mut a = agent.borrow_mut();
            if let Some(record) = a.frames.records.get_mut(&realm) {
                record.parsed = true;
                record.loaded = !connected;
                true
            } else {
                false
            }
        };
        if still_live {
            complete_frame_load_chain::<E>(cx, &agent, if connected { realm } else { parent })?;
        } else {
            schedule_detached_frame_completion::<E>(cx, &agent, &completion_ancestors)?;
        }
        filled.map(|()| cx.undefined())
    }
}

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
                record.loaded = true;
                Some((record.parent, record.owner))
            })
        };
        let Some((parent, owner)) = ready else { break };
        let completion_ancestors = agent.borrow().frames.ancestor_chain(parent);
        dispatch_user_agent_event_in_realm::<E>(cx, completing, "window", "load", false)?;
        let still_live = agent.borrow().frames.records.contains_key(&completing);
        if !still_live {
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
            schedule_detached_frame_completion::<E>(cx, agent, &completion_ancestors)?;
            return Ok(());
        }
        completing = parent;
    }
    Ok(())
}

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
        if agent.borrow().frames.top_realm() != realm {
            return Ok(cx.undefined());
        }
        let pending = agent.borrow_mut().frames.pending_top_load.take();
        if let Some((source, scripts)) = pending.filter(|(source, _)| !source.is_empty()) {
            fill_document::<E>(cx, &h, &source, scripts)?;
        }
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
    let container = {
        let a = agent.borrow();
        match a.frames.records.get(&target) {
            Some(record) => Some(record.parent),
            None if target == a.frames.top_realm() => None,
            None => return Ok(cx.undefined()),
        }
    };
    if frame_source {
        agent.borrow_mut().frames.pending_navigations.retain(|plan| {
            !plan.frame_source || plan.target != target
        });
    }
    let url = crate::fetch::resolve_against(
        Some(source_base.as_deref().unwrap_or(NO_DOCUMENT_URL)),
        &request.url,
    );
    request.url = url.clone();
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
        return Ok(cx.undefined());
    }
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
    for realm in &group {
        let _ = realm_eval::<E>(
            cx,
            *realm,
            "window.dispatchEvent(new Event('pagehide'));             window.dispatchEvent(new Event('unload'))",
        );
    }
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
    } = navigation;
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
        (parent == a.frames.top_realm() && !lazy).then(|| (parent, parent_host.clone()))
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
    let typed_response = eager_frame_owner.filter(|_| http_navigation).and_then(|(parent, owner)| {
        let (fetcher, request) = {
            let owner = owner.borrow();
            let fetcher = owner.fetch.clone()?;
            let request = iframe_navigation_request(&owner, parent, &url, &referrer_policy);
            (fetcher, request)
        };
        fetcher.fetch_iframe(request)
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
        format,
        decode_options,
        container,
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
    let opened = open_document_realm::<E>(cx, agent, plan);
    for realm in discard {
        let _ = E::discard_realm_from_call(cx, realm);
    }
    match opened {
        Ok(_) => Ok(()),
        Err(error) => Err(cx.error(&error.to_string())),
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
            perform_navigation::<E>(cx, &agent, navigation)?;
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
