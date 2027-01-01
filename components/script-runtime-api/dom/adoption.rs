use super::*;
use crate::{MAIN_REALM, RealmId, SharedHost, style_events};
use std::{
    any::Any,
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};

#[derive(Default)]
pub(crate) struct AgentDomState {
    creation_realms: HashMap<u32, RealmId>,
    relocated_reflectors: HashMap<u64, RealmId>,
    hooks: BTreeMap<RealmId, Rc<dyn Any>>,
    observing: HashSet<RealmId>,
    observer_groups: BTreeMap<RealmId, usize>,
    is_reacting: bool,
}

impl AgentDomState {
    pub(crate) fn hook(&self, realm: RealmId) -> Option<Rc<dyn Any>> { self.hooks.get(&realm).cloned() }
    pub(crate) fn register_realm(&mut self, realm: RealmId, arena: u32) {
        self.creation_realms.entry(arena).or_insert(realm);
    }

    pub(crate) fn remove_realm(&mut self, realm: RealmId) {
        self.relocated_reflectors.retain(|_, owner| *owner != realm);
        self.hooks.remove(&realm);
        self.observing.remove(&realm);
        self.observer_groups.remove(&realm);
    }

    pub(crate) fn retire_reflector(&mut self, raw: u64) {
        self.relocated_reflectors.remove(&raw);
    }

    pub(crate) fn custody_of(&self, raw: u64) -> Option<RealmId> {
        self.relocated_reflectors.get(&raw).copied()
    }

    pub(crate) fn note_custody(&mut self, raw: u64, realm: RealmId) {
        self.relocated_reflectors.insert(raw, realm);
    }

    pub(crate) fn creation_realm(&self, arena: u32) -> Option<RealmId> {
        self.creation_realms.get(&arena).copied()
    }

    pub(crate) fn is_observed(&self) -> bool {
        !self.observing.is_empty()
    }
}

pub(crate) struct OwnedNode {
    host: SharedHost,
    realm: RealmId,
    id: NodeId,
}

impl OwnedNode {
    pub(crate) fn id(&self) -> NodeId {
        self.id
    }

    pub(crate) fn raw(&self) -> u64 {
        self.id.raw()
    }

    pub(crate) fn host(&self) -> &SharedHost {
        &self.host
    }

    pub(crate) fn owner_realm(&self) -> RealmId {
        self.realm
    }

    pub(crate) fn with_dom<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        self.with_host(|host| f(&mut host.dom))
    }

    pub(crate) fn with_host<R>(&self, f: impl FnOnce(&mut HostState) -> R) -> R {
        let mut host = self.host.borrow_mut();
        host.settle_document_base();
        let result = f(&mut host);
        host.settle_document_base();
        result
    }
}

pub(crate) fn resolve_owner<C: CallCx + ?Sized>(
    cx: &mut C,
    raw: u64,
) -> Result<OwnedNode, C::Error> {
    let node = find_owner(cx, raw)?;
    let realm = cx.current_realm();
    let agent = node.host.borrow().agent.upgrade();
    if agent.is_some_and(|agent| !agent.borrow().frames.same_origin(realm, node.realm)) {
        return Err(cx.error("SecurityError: cross-origin DOM access"));
    }
    Ok(node)
}

/// For the browser's own steps, which also cross into documents of other origins.
pub(crate) fn find_owner<C: CallCx + ?Sized>(cx: &mut C, raw: u64) -> Result<OwnedNode, C::Error> {
    let Some(start) = current_host(cx) else {
        return Err(cx.error("DOM host is unavailable"));
    };
    let id = NodeId::from_raw(raw);
    let Some((realm, host)) = owner_host(&start, id) else {
        return Err(cx.error("DOM node is no longer live"));
    };
    Ok(OwnedNode { host, realm, id })
}

pub(crate) fn current_host<C: CallCx + ?Sized>(cx: &C) -> Option<SharedHost> {
    cx.host_data()?.downcast::<RefCell<HostState>>().ok()
}

pub(crate) fn owner_host(start: &SharedHost, id: NodeId) -> Option<(RealmId, SharedHost)> {
    let (agent, arena, local) = {
        let host = start.borrow();
        (
            host.agent.upgrade(),
            host.dom.arena_id(),
            host.dom.is_live(id),
        )
    };
    let Some(agent) = agent else {
        return local.then(|| (MAIN_REALM, start.clone()));
    };
    {
        let state = agent.borrow();
        if local {
            if let Some(&realm) = state.dom_adoption.creation_realms.get(&arena) {
                let registered = state.hosts.get(&realm).is_some_and(|host| Rc::ptr_eq(host, start))
                    || state
                        .retired_hosts
                        .get(&realm)
                        .is_some_and(|store| Rc::ptr_eq(&store.host, start));
                if registered
                    && state
                        .dom_adoption
                        .creation_realms
                        .contains_key(&id.origin_arena_id())
                {
                    return Some((realm, start.clone()));
                }
            }
        }
        if state.dom_adoption.creation_realms.contains_key(&arena)
            && state
                .dom_adoption
                .creation_realms
                .contains_key(&id.origin_arena_id())
        {
            return find_store(&state, id);
        }
    }
    let mut state = agent.borrow_mut();
    let arenas: Vec<_> = state
        .hosts
        .iter()
        .map(|(&realm, host)| (realm, host.borrow().dom.arena_id()))
        .collect();
    for (realm, arena) in arenas {
        state.dom_adoption.register_realm(realm, arena);
    }
    find_store(&state, id)
}

fn find_store(state: &crate::AgentState, id: NodeId) -> Option<(RealmId, SharedHost)> {
    state
        .hosts
        .iter()
        .chain(state.retired_hosts.iter().map(|(realm, store)| (realm, &store.host)))
        .find(|(_, host)| host.borrow().dom.is_live(id))
        .map(|(&realm, host)| (realm, host.clone()))
}

pub(crate) fn reflector_realm(start: &SharedHost, id: NodeId) -> Option<RealmId> {
    let (owner, _) = owner_host(start, id)?;
    let Some(agent) = start.borrow().agent.upgrade() else {
        return Some(owner);
    };
    let state = agent.borrow();
    let realm = state
        .dom_adoption
        .relocated_reflectors
        .get(&id.raw())
        .copied()
        .or_else(|| {
            state
                .dom_adoption
                .creation_realms
                .get(&id.origin_arena_id())
                .copied()
        })
        .filter(|realm| state.hosts.contains_key(realm))
        .or_else(|| super::retained::custody_for(&state, owner));
    realm.or(Some(owner))
}

pub(crate) fn preserve_reflectors<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<std::cell::RefCell<crate::AgentState>>,
    retiring: &[RealmId],
    retain: bool,
) -> Result<super::retained::CustodyPlan, E::Error> {
    let mut moves: BTreeMap<(RealmId, RealmId), Vec<u64>> = BTreeMap::new();
    let current = cx.current_realm();
    let plan;
    {
        let state = agent.borrow();
        plan = super::retained::plan(&state, current, retiring, retain);
        super::retained::custody_moves(&state, retiring, &plan, &mut moves);
        for (&owner, host) in &state.hosts {
            if retiring.contains(&owner) {
                continue;
            }
            for id in host.borrow().pins.iter() {
                let source = state
                    .dom_adoption
                    .relocated_reflectors
                    .get(&id.raw())
                    .copied()
                    .or_else(|| {
                        state
                            .dom_adoption
                            .creation_realms
                            .get(&id.origin_arena_id())
                            .copied()
                    });
                if let Some(source) = source.filter(|source| retiring.contains(source)) {
                    moves.entry((source, owner)).or_default().push(id.raw());
                }
            }
        }
    }
    for ((source, destination), ids) in moves {
        cx.relocate_reflectors(source, destination, &ids)
            .map_err(|error| cx.error(&format!("DOM reflector relocation: {error}")))?;
        let mut state = agent.borrow_mut();
        for raw in ids {
            state
                .dom_adoption
                .relocated_reflectors
                .insert(raw, destination);
        }
    }
    super::retained::rehome(&mut agent.borrow_mut(), &plan);
    Ok(plan)
}

pub(crate) fn host_for_call<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<SharedHost> {
    let host = current_host(cx)?;
    let arg = cx.arg(0);
    if let Some(raw) = cx.reflector_data(&arg) {
        return owner_host(&host, NodeId::from_raw(raw)).map(|(_, owner)| owner);
    }
    Some(host)
}

pub(crate) fn validate<C: CallCx + ?Sized>(cx: &mut C, raw: u64) -> Result<(), C::Error> {
    resolve_owner(cx, raw).map(|_| ())
}

pub(crate) struct NoteCanvasContext;
impl<E: ScriptEngine> NativeFn<E> for NoteCanvasContext {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let canvas = cx.arg(0);
        if let Some(raw) = cx.reflector_data(&canvas) {
            let owned = resolve_owner(cx, raw)?;
            let id = owned.raw();
            owned.with_host(|host| host.canvas_contexts.insert(id));
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn require_same_owner<C: CallCx + ?Sized>(
    cx: &mut C,
    nodes: &[&OwnedNode],
) -> Result<(), C::Error> {
    if nodes
        .windows(2)
        .any(|pair| !Rc::ptr_eq(&pair[0].host, &pair[1].host))
    {
        return Err(cx.error("Cross-arena mutation requires an adoption transaction"));
    }
    Ok(())
}

pub(crate) struct RegisterHooks;
impl<E: ScriptEngine> NativeFn<E> for RegisterHooks {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let hook = cx.arg(0);
        if let Some(host) = current_host(cx) {
            let agent = host.borrow().agent.upgrade();
            if let Some(agent) = agent {
                let realm = cx.current_realm();
                let mut state = agent.borrow_mut();
                state
                    .dom_adoption
                    .hooks
                    .entry(realm)
                    .or_insert_with(|| Rc::new(hook));
                let observing = !state.dom_adoption.observing.is_empty();
                let reacting = state.dom_adoption.is_reacting;
                drop(state);
                host.borrow_mut().dom.set_observing(observing);
                host.borrow_mut().dom.set_reaction_recording(reacting);
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn call_hook<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    op: &str,
    mut args: Vec<E::Value>,
) -> Result<E::Value, E::Error> {
    let hook = current_host(cx)
        .and_then(|h| h.borrow().agent.upgrade())
        .and_then(|a| a.borrow().dom_adoption.hooks.get(&realm).cloned());
    let Some(hook) = hook else {
        return Ok(cx.undefined());
    };
    let Some(function) = hook.downcast_ref::<E::Value>() else {
        return Err(cx.error("DOM hook engine mismatch"));
    };
    args.insert(0, cx.make_string(op)?);
    let this = cx.undefined();
    E::call_from_call(cx, function, &this, &args)
}

pub(crate) fn dispatch_user_agent_event<E: ScriptEngine>(
    engine: &mut E,
    agent: &Rc<std::cell::RefCell<crate::AgentState>>,
    realm: RealmId,
    target: E::Value,
    event_type: &str,
    bubbles: bool,
) -> Result<(), crate::RealmError> {
    let hook = agent.borrow().dom_adoption.hooks.get(&realm).cloned();
    let Some(hook) = hook else { return Ok(()) };
    let function = hook
        .downcast_ref::<E::Value>()
        .ok_or(crate::RealmError::Unsupported)?;
    let op = engine.eval_in_realm(realm, "('uaEvent')")?;
    let event_type = engine.eval_in_realm(realm, &format!("({})", crate::js_str(event_type)))?;
    let bubbles = engine.eval_in_realm(realm, if bubbles { "true" } else { "false" })?;
    let this = engine.eval_in_realm(realm, "void 0")?;
    engine.call_function(function, &this, &[op, target, event_type, bubbles])?;
    Ok(())
}

pub(crate) fn dispatch_user_agent_event_from_call<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    realm: RealmId,
    target: E::Value,
    event_type: &str,
    bubbles: bool,
) -> Result<(), E::Error> {
    let event_type = cx.make_string(event_type)?;
    let bubbles = E::eval_from_call(cx, if bubbles { "true" } else { "false" })
        .map_err(|error| cx.error(&error.to_string()))?;
    call_hook::<E>(cx, realm, "uaEvent", vec![target, event_type, bubbles])?;
    Ok(())
}

pub(crate) fn apply_gc_policy<E: ScriptEngine>(
    rt: &mut crate::Runtime<E>,
    realm: RealmId,
    clear: &str,
    spec: &str,
) -> Result<(), crate::RealmError> {
    let hook = rt.agent.borrow().dom_adoption.hooks.get(&realm).cloned();
    let Some(hook) = hook else { return Ok(()) };
    let function = hook
        .downcast_ref::<E::Value>()
        .ok_or(crate::RealmError::Unsupported)?;
    let make = |engine: &mut E, text: &str| {
        engine
            .eval(&format!("({})", crate::js_str(text)))
            .map_err(|_| crate::RealmError::Unsupported)
    };
    let op = make(&mut rt.engine, "gcPolicy")?;
    let clear = make(&mut rt.engine, clear)?;
    let spec = make(&mut rt.engine, spec)?;
    let this = rt
        .engine
        .eval("void 0")
        .map_err(|_| crate::RealmError::Unsupported)?;
    rt.engine
        .call_function(function, &this, &[op, clear, spec])?;
    Ok(())
}

fn same_origin_realms<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Vec<RealmId> {
    let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return vec![];
    };
    let realm = cx.current_realm();
    let agent = agent.borrow();
    agent
        .hosts
        .keys()
        .copied()
        .filter(|&r| agent.frames.same_origin(realm, r))
        .collect()
}

pub(crate) struct AgentDispatch;
impl<E: ScriptEngine> NativeFn<E> for AgentDispatch {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let op_arg = cx.arg(0);
        let op = cx.value_to_string(&op_arg)?;
        match op.as_str() {
            "wrap" => {
                let value = cx.arg(1);
                let Some(raw) = cx.reflector_data(&value) else {
                    return Ok(cx.undefined());
                };
                validate(cx, raw)?;
                let host = current_host(cx).unwrap();
                let realm = reflector_realm(&host, NodeId::from_raw(raw)).unwrap();
                if realm == cx.current_realm() {
                    return Ok(cx.undefined());
                }
                call_hook::<E>(cx, realm, &op, vec![value])
            },
            "recordNode" => {
                let value = cx.arg(1);
                let Ok(raw) = cx.value_to_string(&value)?.parse::<u64>() else {
                    return Ok(cx.make_null());
                };
                if validate(cx, raw).is_err() {
                    return Ok(cx.make_null());
                }
                super::reflect_pinned::<E>(cx, raw)
            },
            "prepareAdoption" | "adopt" => transfer::<E>(cx, op == "adopt"),
            "prepareScripts" => {
                let parent_ref = cx.arg(1);
                let Some(raw) = cx.reflector_data(&parent_ref) else {
                    return Ok(cx.undefined());
                };
                validate(cx, raw)?;
                let host = current_host(cx).unwrap();
                let (realm, _) = owner_host(&host, NodeId::from_raw(raw)).unwrap();
                let parent = cx.arg(2);
                let roots = cx.arg(3);
                call_hook::<E>(cx, realm, "prepareScripts", vec![parent, roots])
            },
            "moGroup" => {
                let target = cx.arg(1);
                let raw = cx
                    .reflector_data(&target)
                    .ok_or_else(|| cx.error("DOM group requires a node reflector"))?;
                validate(cx, raw)?;
                let flag = cx.arg(2);
                let on = cx.value_to_string(&flag)? == "1";
                let host = current_host(cx).unwrap();
                let (realm, owner) = owner_host(&host, NodeId::from_raw(raw)).unwrap();
                let agent = host.borrow().agent.upgrade().unwrap();
                let transition = {
                    let mut state = agent.borrow_mut();
                    let depth = state.dom_adoption.observer_groups.entry(realm).or_default();
                    if on {
                        let first = *depth == 0;
                        *depth += 1;
                        first
                    } else {
                        *depth = depth.saturating_sub(1);
                        *depth == 0
                    }
                };
                if transition {
                    owner.borrow_mut().dom.set_observer_group(on);
                }
                Ok(cx.undefined())
            },
            "moActive" => {
                let value = cx.arg(1);
                let on = cx.value_to_string(&value)? == "true";
                let realm = cx.current_realm();
                if let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) {
                    let (hosts, any) = {
                        let mut a = agent.borrow_mut();
                        if on {
                            a.dom_adoption.observing.insert(realm);
                        } else {
                            a.dom_adoption.observing.remove(&realm);
                        }
                        (super::retained::all_stores(&a), !a.dom_adoption.observing.is_empty())
                    };
                    for host in hosts.values() {
                        host.borrow_mut().dom.set_observing(any);
                    }
                }
                Ok(cx.undefined())
            },
            "ceActive" => {
                if let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) {
                    agent.borrow_mut().dom_adoption.is_reacting = true;
                    let hosts = super::retained::all_stores(&agent.borrow());
                    for host in hosts.values() {
                        host.borrow_mut().dom.set_reaction_recording(true);
                    }
                }
                Ok(cx.undefined())
            },
            "ceReport" | "cePrototype" => {
                let function = cx.arg(1);
                let given = cx.arg(2);
                let realm = match cx.function_realm(&function) {
                    Some(realm) => realm,
                    None => cx.current_realm(),
                };
                call_hook::<E>(cx, realm, &op, vec![given])
            },
            "ceFlush" => {
                let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) else {
                    return Ok(cx.undefined());
                };
                let (stores, hosts) = {
                    let a = agent.borrow();
                    (super::retained::all_stores(&a), a.hosts.clone())
                };
                for (source, host) in &stores {
                    let encoded = {
                        let mut host = host.borrow_mut();
                        if !host.dom.has_reaction_candidates() {
                            continue;
                        }
                        let candidates = host.dom.take_reaction_candidates();
                        super::custom_elements::encode(&candidates, &host.dom)
                    };
                    if encoded.is_empty() {
                        continue;
                    }
                    let reader = {
                        let agent = agent.borrow();
                        let current = cx.current_realm();
                        [current, *source].into_iter().chain(hosts.keys().copied()).find(|realm| {
                            agent.dom_adoption.hooks.contains_key(realm)
                                && agent.frames.same_origin(*source, *realm)
                        })
                    };
                    if let Some(realm) = reader {
                        let blob = cx.make_string(&encoded)?;
                        call_hook::<E>(cx, realm, "ceRecords", vec![blob])?;
                    }
                }
                Ok(cx.undefined())
            },
            "slotSignals" => {
                let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) else {
                    return Ok(cx.undefined());
                };
                let stores = super::retained::all_stores(&agent.borrow());
                for (source, host) in &stores {
                    if !host.borrow_mut().dom.announce_slot_changes() {
                        continue;
                    }
                    let current = cx.current_realm();
                    let reader = {
                        let agent = agent.borrow();
                        let others = agent.hosts.keys().copied();
                        [*source, current].into_iter().chain(others).find(|realm| {
                            agent.dom_adoption.hooks.contains_key(realm)
                                && agent.frames.same_origin(*source, *realm)
                        })
                    };
                    let Some(realm) = reader else {
                        host.borrow_mut().dom.take_slot_changes();
                        continue;
                    };
                    let source = cx.make_string(&source.to_string())?;
                    call_hook::<E>(cx, realm, "slotSignals", vec![source])?;
                }
                Ok(cx.undefined())
            },
            "slotChanges" => {
                let source = cx.arg(1);
                let source = cx.value_to_string(&source)?;
                let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) else {
                    return cx.make_string("");
                };
                let stores = super::retained::all_stores(&agent.borrow());
                let slots = stores
                    .iter()
                    .find(|(realm, _)| realm.to_string() == source)
                    .map(|(_, host)| host.borrow_mut().dom.take_slot_changes())
                    .unwrap_or_default();
                let slots: Vec<String> = slots.iter().map(|id| id.raw().to_string()).collect();
                cx.make_string(&slots.join(","))
            },
            "moFlush" => {
                let Some(agent) = current_host(cx).and_then(|h| h.borrow().agent.upgrade()) else {
                    return Ok(cx.undefined());
                };
                let (stores, hosts) = {
                    let a = agent.borrow();
                    (super::retained::all_stores(&a), a.hosts.clone())
                };
                for (source, host) in &stores {
                    if agent
                        .borrow()
                        .dom_adoption
                        .observer_groups
                        .get(source)
                        .copied()
                        .unwrap_or(0)
                        > 0
                    {
                        continue;
                    }
                    let encoded = {
                        let mut host = host.borrow_mut();
                        let records = host.dom.take_observed();
                        super::mutation_observer::encode(&records, &host.dom)
                    };
                    if encoded.is_empty() {
                        continue;
                    }
                    for &realm in hosts.keys() {
                        if agent.borrow().frames.same_origin(*source, realm) {
                            let blob = cx.make_string(&encoded)?;
                            call_hook::<E>(cx, realm, "moRecords", vec![blob])?;
                        }
                    }
                }
                Ok(cx.undefined())
            },
            "owners" | "adopted" | "connect" | "disconnect" | "templateOwners" | "rangeRemove"
            | "rangeInsert" | "rangeReplace" | "rangeData" | "rangeSplit" | "rangeMerge" => {
                let count = match op.as_str() {
                    "owners" => 2,
                    "adopted" | "rangeSplit" => 3,
                    "rangeData" | "rangeMerge" => 4,
                    _ => 1,
                };
                for realm in same_origin_realms::<E>(cx) {
                    let args = (1..=count).map(|i| cx.arg(i)).collect();
                    call_hook::<E>(cx, realm, &op, args)?;
                }
                Ok(cx.undefined())
            },
            _ => Err(cx.error("Unknown private DOM coordination operation")),
        }
    }
}

fn transfer<E: ScriptEngine>(cx: &mut E::CallCx<'_>, mutate: bool) -> Result<E::Value, E::Error> {
    let parent = cx.arg(1);
    let node = cx.arg(2);
    let (Some(parent), Some(node)) = (cx.reflector_data(&parent), cx.reflector_data(&node)) else {
        return Err(cx.error("DOM adoption requires genuine node reflectors"));
    };
    validate(cx, parent)?;
    validate(cx, node)?;
    let host = current_host(cx).unwrap();
    let (destination_realm, destination_host) = owner_host(&host, NodeId::from_raw(parent)).unwrap();
    let (source_realm, source) = owner_host(&host, NodeId::from_raw(node)).unwrap();
    if source_realm == destination_realm {
        return Ok(cx.undefined());
    }
    let node = NodeId::from_raw(node);
    let ids = {
        let source = source.borrow();
        let destination = destination_host.borrow();
        source
            .dom
            .preflight_subtree_transfer_to(&destination.dom, node)
    }
    .map_err(|e| cx.error(&format!("NotSupportedError: cross-arena subtree {e:?}")))?;
    let agent = current_host(cx).and_then(|h| h.borrow().agent.upgrade());
    let unsupported = {
        let source = source.borrow();
        ids.iter().any(|&id| {
            source
                .dom
                .element_name(id)
                .is_some_and(|name| match &*name.local {
                    "canvas" => source.canvas_contexts.contains(&id.raw()),
                    "iframe" | "object" | "embed" => {
                        mutate
                            && agent
                                .as_ref()
                                .is_some_and(|agent| agent.borrow().frames.holds_context(id))
                    },
                    _ => false,
                })
        })
    };
    if unsupported {
        return Err(cx.error("NotSupportedError: cross-arena host-owned element"));
    }
    if !mutate {
        return cx.make_string("transfer");
    }
    let mut source = source.borrow_mut();
    let mut destination = destination_host.borrow_mut();
    source.document_base_url();
    destination.document_base_url();
    let (started, in_turn): (Vec<_>, Vec<_>) = (
        ids.iter()
            .copied()
            .filter(|&id| super::markup_insertion::script_started(&source, id))
            .collect(),
        ids.iter()
            .copied()
            .filter(|id| source.scripts.in_turn.remove(id))
            .collect(),
    );
    source
        .dom
        .transfer_detached_subtree_preserving_mutations_to(&mut destination.dom, node)
        .map_err(|e| cx.error(&format!("NotSupportedError: cross-arena subtree {e:?}")))?;
    source.document_base_url();
    destination.document_base_url();
    for &id in &ids {
        if source.pins.unpin(id) {
            destination.pins.pin(id);
        }
    }
    destination.markup.already_started.extend(started);
    destination.scripts.in_turn.extend(in_turn);
    source
        .style_events
        .hand_over(&ids, &mut destination.style_events);
    drop((source, destination));
    if let Some(agent) = agent {
        style_events::queue(&agent, destination_realm, &destination_host);
    }
    cx.make_string("transfer")
}

#[cfg(test)]
mod owner_lookup_tests {
    use super::*;

    #[test]
    fn public_store_replacement_refreshes_owner_without_reassigning_imported_birth_realm() {
        let agent = Rc::new(RefCell::new(crate::AgentState::default()));
        let source: SharedHost = Rc::new(RefCell::new(HostState::default()));
        let destination: SharedHost = Rc::new(RefCell::new(HostState::default()));
        source.borrow_mut().agent = Rc::downgrade(&agent);
        destination.borrow_mut().agent = Rc::downgrade(&agent);
        agent.borrow_mut().register(MAIN_REALM, source.clone());
        agent
            .borrow_mut()
            .register(MAIN_REALM + 1, destination.clone());
        let imported = source.borrow_mut().dom.create_text("retained");
        source
            .borrow_mut()
            .dom
            .transfer_detached_subtree_to(&mut destination.borrow_mut().dom, imported)
            .unwrap();
        source.borrow_mut().dom = ScriptedDom::new();
        let fresh = source.borrow_mut().dom.create_text("fresh");
        let (realm, owner) = owner_host(&source, fresh).unwrap();
        assert_eq!(realm, MAIN_REALM);
        assert!(Rc::ptr_eq(&owner, &source));
        let (realm, owner) = owner_host(&source, imported).unwrap();
        assert_eq!(realm, MAIN_REALM + 1);
        assert!(Rc::ptr_eq(&owner, &destination));
        assert_eq!(reflector_realm(&destination, imported), Some(MAIN_REALM));
    }
}
