use std::cell::RefCell;
use std::rc::Rc;

use genet_events::{
    DispatchOutcome, EventInit, EventPath, Invocation, InvokeResult, Invoker, ListenerSpec, Owner,
    PathItem, Registry, RelatedNode, TargetKey, build_path, dispatch_walk,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::checkpoint::{EventTask, perform_from_call};
use crate::dom::adoption::{current_host, owner_host, resolve_owner};
use crate::{AgentState, Runtime};

mod activation;
pub(crate) use activation::link_policy;
mod erase;
mod rebind;
mod listener;

pub type DeferredForeignWork = Box<dyn FnOnce(&mut ScriptedDom)>;
pub(crate) type ForeignWork = Box<dyn FnMut(u64) -> Vec<DeferredForeignWork>>;

impl<E: ScriptEngine> Runtime<E> {
    pub fn events(&self) -> Rc<RefCell<Registry>> {
        self.agent.borrow().events.clone()
    }

    pub fn set_foreign_invoker(&mut self, invoker: Option<Box<dyn Invoker>>) {
        self.agent.borrow_mut().foreign_invoker = invoker.map(|i| Rc::new(RefCell::new(i)));
    }

    pub fn set_foreign_work(
        &mut self,
        take: impl FnMut(u64) -> Vec<DeferredForeignWork> + 'static,
    ) {
        self.agent.borrow_mut().foreign_work = Some(Rc::new(RefCell::new(Box::new(take))));
    }

    pub fn trace_authoring_events(&mut self) -> genet_events::DispatchTrace {
        self.agent
            .borrow_mut()
            .event_trace
            .get_or_insert_with(Default::default)
            .clone()
    }
}

pub(crate) fn registry<C: CallCx + ?Sized>(cx: &C) -> Option<Rc<RefCell<Registry>>> {
    let agent = current_host(cx)?.borrow().agent.upgrade()?;
    let events = agent.borrow().events.clone();
    Some(events)
}

fn key_string(key: TargetKey) -> String {
    match key {
        TargetKey::Node(id) => format!("n{}", id.raw()),
        TargetKey::Window(id) => format!("w{id}"),
        TargetKey::Object(id) => format!("o{id}"),
    }
}

fn parse_key_string(text: &str) -> Option<TargetKey> {
    let (kind, digits) = text.split_at(text.chars().next()?.len_utf8());
    let n: u64 = digits.parse().ok()?;
    match kind {
        "n" => Some(TargetKey::Node(NodeId::from_raw(n))),
        "w" => Some(TargetKey::Window(n)),
        "o" => Some(TargetKey::Object(n)),
        _ => None,
    }
}

fn target_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<Option<TargetKey>, C::Error> {
    let value = cx.arg(index);
    if let Some(raw) = cx.reflector_data(&value) {
        return Ok(Some(TargetKey::Node(NodeId::from_raw(raw))));
    }
    let text = cx.value_to_string(&value)?;
    Ok(parse_key_string(&text))
}

fn string_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<String, C::Error> {
    let value = cx.arg(index);
    cx.value_to_string(&value)
}

fn token_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<u64, C::Error> {
    Ok(string_arg(cx, index)?.parse().unwrap_or(0))
}

pub(crate) struct EvAdd;
impl<E: ScriptEngine> NativeFn<E> for EvAdd {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(target) = target_arg(cx, 0)? else {
            return cx.make_string("0");
        };
        let event_type = string_arg(cx, 1)?;
        let token = token_arg(cx, 2)?;
        let flags = string_arg(cx, 3)?;
        let owner = Owner::SCRIPT;
        let capture = flags.contains('c');
        let added = registry(cx).is_some_and(|registry| {
            registry
                .borrow_mut()
                .add(
                    target,
                    ListenerSpec {
                        owner,
                        token,
                        event_type: event_type.clone(),
                        capture,
                        once: flags.contains('o'),
                        passive: flags.contains('p'),
                    },
                )
                .is_some()
        });
        if added {
            rebind::record(cx, target, &event_type, token, capture);
        }
        cx.make_string(if added { "1" } else { "0" })
    }
}

pub(crate) struct EvRemove;
impl<E: ScriptEngine> NativeFn<E> for EvRemove {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(target) = target_arg(cx, 0)? else {
            return cx.make_string("0");
        };
        let event_type = string_arg(cx, 1)?;
        let token = token_arg(cx, 2)?;
        let capture = string_arg(cx, 3)? == "1";
        let owner = Owner::SCRIPT;
        let result = registry(cx).map_or("0", |registry| {
            let mut registry = registry.borrow_mut();
            if !registry.remove(target, owner, token, &event_type, capture) {
                "0"
            } else if registry.token_in_use(target, owner, token) {
                "1"
            } else {
                "2"
            }
        });
        if result == "2" {
            if let Some(agent) = current_host(cx).and_then(|host| host.borrow().agent.upgrade()) {
                rebind::forget(&mut agent.borrow_mut(), token);
            }
        }
        cx.make_string(result)
    }
}

pub(crate) struct EvHasListeners;
impl<E: ScriptEngine> NativeFn<E> for EvHasListeners {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let found = match (target_arg(cx, 0)?, registry(cx)) {
            (Some(target), Some(registry)) => registry.borrow().has_listeners(target),
            _ => false,
        };
        cx.make_string(if found { "1" } else { "0" })
    }
}

pub(crate) struct EvNewId;
impl<E: ScriptEngine> NativeFn<E> for EvNewId {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = current_host(cx)
            .and_then(|host| host.borrow().agent.upgrade())
            .map_or(0, |agent| {
                let mut agent = agent.borrow_mut();
                agent.next_event_target += 1;
                agent.next_event_target
            });
        cx.make_string(&id.to_string())
    }
}

pub(crate) struct EvDropObject;
impl<E: ScriptEngine> NativeFn<E> for EvDropObject {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let (Some(registry), Ok(id)) = (registry(cx), string_arg(cx, 0)) {
            if let Ok(id) = id.parse() {
                let target = TargetKey::Object(id);
                registry.borrow_mut().drop_target(target);
                if let Some(agent) = current_host(cx).and_then(|host| host.borrow().agent.upgrade())
                {
                    for bindings in agent.borrow_mut().script_bindings.values_mut() {
                        bindings.forget_script_target(target);
                    }
                }
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct EvComposedPath;
impl<E: ScriptEngine> NativeFn<E> for EvComposedPath {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = token_arg(cx, 0)?;
        let keys = registry(cx)
            .map(|registry| registry.borrow().composed_path(id))
            .unwrap_or_default();
        let text = keys
            .into_iter()
            .map(key_string)
            .collect::<Vec<_>>()
            .join(",");
        cx.make_string(&text)
    }
}

fn path_for<C: CallCx + ?Sized>(
    cx: &mut C,
    target: TargetKey,
    parents: &[TargetKey],
    window: Option<u64>,
    event_type: &str,
    composed: bool,
) -> Result<Option<EventPath>, C::Error> {
    let TargetKey::Node(id) = target else {
        let item = |target, adjusted| PathItem {
            target,
            adjusted,
            related: None,
            in_shadow_tree: false,
            root_of_closed_tree: false,
            slot_in_closed_tree: false,
        };
        let mut items = vec![item(target, Some(target))];
        items.extend(parents.iter().map(|&parent| item(parent, None)));
        return Ok(Some(EventPath {
            items,
            clear_targets: false,
        }));
    };
    let owned = resolve_owner(cx, id.raw())?;
    Ok(owned.with_dom(|dom| {
        dom.is_live(id)
            .then(|| build_path(dom, target, window, event_type, composed))
    }))
}

fn window_arg<C: CallCx + ?Sized>(cx: &mut C, index: usize) -> Result<Option<u64>, C::Error> {
    Ok(string_arg(cx, index)?.parse().ok())
}

pub(crate) struct EvHasNonPassive;
impl<E: ScriptEngine> NativeFn<E> for EvHasNonPassive {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (Some(target), Some(registry)) = (target_arg(cx, 0)?, registry(cx)) else {
            return cx.make_string("0");
        };
        let event_type = string_arg(cx, 1)?;
        let window = window_arg(cx, 2)?;
        let Some(path) = path_for(cx, target, &[], window, &event_type, true)? else {
            return cx.make_string("0");
        };
        let keys: Vec<TargetKey> = path.items.iter().map(|item| item.target).collect();
        let found = registry.borrow().has_non_passive(&keys, &event_type);
        cx.make_string(if found { "1" } else { "0" })
    }
}

struct ScriptInvoker<'a, 'cx, E: ScriptEngine + 'cx> {
    cx: &'a mut E::CallCx<'cx>,
    hook: E::Value,
    failure: Option<E::Error>,
    foreign: Option<Rc<RefCell<Box<dyn Invoker>>>>,
    agent: Rc<RefCell<AgentState>>,
    from_task: bool,
    fallback: Option<&'static str>,
    activation: Option<genet_scripted_dom::activation::Activation>,
    dispatch_id: Option<u64>,
}

impl<'cx, E: ScriptEngine + 'cx> ScriptInvoker<'_, 'cx, E> {
    fn call(&mut self, args: Vec<E::Value>) -> Option<String> {
        let this = self.cx.undefined();
        match E::call_from_call(self.cx, &self.hook, &this, &args) {
            Ok(value) => self.cx.value_to_string(&value).ok(),
            Err(error) => {
                self.failure.get_or_insert(error);
                None
            },
        }
    }
    fn string(&mut self, text: &str) -> Option<E::Value> {
        self.cx.make_string(text).ok()
    }
    fn listener_depth(&self, delta: i32) {
        let depth = &self.agent.borrow().listener_depth;
        depth.set(depth.get().saturating_add_signed(delta));
    }
}

impl<'cx, E: ScriptEngine + 'cx> Invoker for ScriptInvoker<'_, 'cx, E> {
    fn fallback_type(&self) -> Option<&'static str> { self.fallback }

    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult {
        self.dispatch_id = Some(call.dispatch);
        if call.listener.owner != Owner::SCRIPT {
            let passive = call.in_passive;
            let mut result = self
                .foreign
                .as_ref()
                .and_then(|foreign| foreign.try_borrow_mut().ok())
                .map_or_else(InvokeResult::default, |mut foreign| foreign.invoke(call));
            if result.canceled {
                let op = self.string("foreignCancel");
                let event = self.cx.arg(1);
                result.canceled = !passive
                    && op.is_some_and(|op| self.call(vec![op, event]).as_deref() == Some("1"));
            }
            return result;
        }
        let checkpoint = self.from_task && self.agent.borrow().listener_depth.get() == 0;
        if call.listener.once {
            rebind::forget(&mut self.agent.borrow_mut(), call.listener.token);
        }
        let flags = format!(
            "{}{}{}{}",
            call.phase as u8,
            if call.in_shadow_tree { "s" } else { "" },
            if call.in_passive { "p" } else { "" },
            if checkpoint { "k" } else { "" }
        );
        let target = call.target.map(key_string).unwrap_or_default();
        let (Some(op), Some(current), Some(token), Some(target), Some(flags), Some(id)) = (
            self.string("invoke"),
            self.string(&key_string(call.current_target)),
            self.string(&call.listener.token.to_string()),
            self.string(&target),
            self.string(&flags),
            self.string(&call.dispatch.to_string()),
        ) else {
            return InvokeResult::default();
        };
        let mut args = vec![
            op,
            current,
            token,
            self.cx.arg(1),
            target,
            flags,
            id,
            self.cx.arg(2),
        ];
        if let Some(value) = call.related.and_then(|key| self.string(&key_string(key))) {
            args.push(value);
        }
        self.listener_depth(1);
        let mut bits = self
            .call(args)
            .and_then(|text| text.parse::<u8>().ok())
            .unwrap_or(0);
        self.listener_depth(-1);
        if checkpoint {
            if self.failure.is_none() {
                perform_from_call::<E>(self.cx, &self.agent);
            }
            if let (Some(op), Some(threw)) = (
                self.string("finish"),
                self.string(if bits & 8 != 0 { "1" } else { "" }),
            ) {
                let args = vec![op, threw, self.cx.arg(1)];
                bits = self
                    .call(args)
                    .and_then(|text| text.parse::<u8>().ok())
                    .unwrap_or(bits & 7);
            }
        }
        InvokeResult {
            stop_propagation: bits & 1 != 0,
            stop_immediate: bits & 2 != 0,
            canceled: bits & 4 != 0,
        }
    }

    fn listener_generation(
        &self,
        target: TargetKey,
        listener: &genet_events::Listener,
    ) -> Option<u64> {
        if listener.owner == Owner::SCRIPT {
            return self
                .agent
                .borrow()
                .script_bindings
                .values()
                .find_map(|bindings| {
                    bindings
                        .lookup(Owner::SCRIPT, listener.token)
                        .filter(|slot| slot.target == target)
                        .map(|slot| slot.generation)
                });
        }
        self.foreign
            .as_ref()?
            .try_borrow()
            .ok()?
            .listener_generation(target, listener)
    }

    fn is_activation_target(&mut self, target: &TargetKey) -> bool {
        self.begin_click(*target)
    }
}

pub(crate) struct EvDispatch;
impl<E: ScriptEngine> NativeFn<E> for EvDispatch {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(target) = target_arg(cx, 0)? else {
            return cx.make_string("00");
        };
        let window = window_arg(cx, 3)?;
        let event_type = string_arg(cx, 4)?;
        let flags = string_arg(cx, 5)?;
        let has = |c: char| flags.contains(c);
        let event = EventInit {
            event_type: event_type.clone(),
            bubbles: has('b'),
            stop_propagation: has('s'),
            stop_immediate: has('i'),
            canceled: has('x'),
            activation_event: has('a'),
        };
        let Some(agent) = current_host(cx).and_then(|host| host.borrow().agent.upgrade()) else {
            return cx.make_string("00");
        };
        let registry = agent.borrow().events.clone();
        let other = if has('r') { target_arg(cx, 8)? } else { None };
        let related = match other {
            Some(TargetKey::Node(node)) => resolve_owner(cx, node.raw())?
                .with_dom(|dom| dom.is_live(node).then(|| RelatedNode::new(dom, node))),
            _ => None,
        };
        let fallback = if has('t') { genet_events::trusted_fallback(&event_type) } else { None };
        let is_heard = event.activation_event || registry.borrow().has_type(&event_type)
            || fallback.is_some_and(|name| registry.borrow().has_type(name));
        if !is_heard && !leaves_a_shadow_tree(cx, target, related.as_ref())? {
            return cx.make_string(if event.canceled { "10" } else { "00" });
        }
        let parents: Vec<TargetKey> = string_arg(cx, 7)?
            .split(',')
            .filter_map(parse_key_string)
            .collect();
        let Some(mut path) = path_for(cx, target, &parents, window, &event_type, has('c'))? else {
            return cx.make_string("00");
        };
        if let (true, TargetKey::Node(id)) = (has('d'), target) {
            resolve_owner(cx, id.raw())?.with_dom(|dom| {
                let refusing = path.items.iter().position(
                    |item| matches!(item.target, TargetKey::Node(node) if dom.refuses_clicks(node)),
                );
                path.items.truncate(refusing.unwrap_or(path.items.len()));
            });
            if path.items.is_empty() {
                return cx.make_string("00");
            }
        }
        if let (Some(related), Some(TargetKey::Node(other))) = (related, other) {
            let place = if let TargetKey::Node(id) = target { id } else { other };
            resolve_owner(cx, place.raw())?.with_dom(|dom| path.relate(dom, &related));
        }
        let hook = cx.arg(6);
        let foreign = agent.borrow().foreign_invoker.clone();
        let work = agent.borrow().foreign_work.clone();
        let target_host = work
            .as_ref()
            .and_then(|_| current_host(cx))
            .and_then(|current| match target {
                TargetKey::Node(node) => owner_host(&current, node).map(|(_, owner)| owner),
                _ => Some(current),
            });
        let trace = agent.borrow().event_trace.clone();
        let from_task = !has('j')
            && agent.borrow().event_task_depth.get() > 0
            && E::execution_capabilities().pump_from_call;
        let mut invoker = ScriptInvoker::<E> {
            cx,
            hook,
            failure: None,
            foreign,
            agent,
            from_task, fallback,
            activation: None,
            dispatch_id: None,
        };
        let (trace_id, outcome) = if let Some(trace) = &trace {
            let (id, outcome) = trace.walk(&registry, path, &event, &mut invoker);
            (Some(id), outcome)
        } else {
            (None, dispatch_walk(&registry, path, &event, &mut invoker))
        };
        if let (Some(dispatch_id), Some(work), Some(host)) =
            (invoker.dispatch_id, work, target_host)
        {
            let pending = work
                .try_borrow_mut()
                .ok()
                .map_or_else(Vec::new, |mut work| work(dispatch_id));
            if !pending.is_empty() {
                let mut host = host.borrow_mut();
                for apply in pending {
                    apply(&mut host.dom);
                }
                host.document_base_url();
            }
        }
        if let (false, Some(target)) = (outcome.canceled, outcome.activation) {
            if let Some((trace, id)) = trace.as_ref().zip(trace_id) {
                trace.record_activation(id, target);
            }
        }
        let action = invoker.finish_click(target, outcome.activation, outcome.canceled, has('h'))?;
        if let Some((trace, id)) = trace.as_ref().zip(trace_id) {
            trace.record_completion(id, &outcome);
        }
        if let Some(error) = invoker.failure {
            return Err(error);
        }
        cx.make_string(&format!(
            "{}{}{action}",
            u8::from(outcome.canceled),
            targets_after(&outcome, target, other)
        ))
    }
}

fn leaves_a_shadow_tree<C: CallCx + ?Sized>(
    cx: &mut C,
    target: TargetKey,
    related: Option<&RelatedNode>,
) -> Result<bool, C::Error> {
    if related.is_some_and(RelatedNode::is_in_shadow_tree) {
        return Ok(true);
    }
    let TargetKey::Node(id) = target else {
        return Ok(false);
    };
    Ok(resolve_owner(cx, id.raw())?.with_dom(|dom| dom.containing_shadow_root_of(id).is_some()))
}

fn targets_after(
    outcome: &DispatchOutcome,
    target: TargetKey,
    related: Option<TargetKey>,
) -> String {
    let Some(last) = outcome.last_target else {
        return "3".to_owned();
    };
    if outcome.clear_targets {
        return "1".to_owned();
    }
    let last_related = outcome.last_related.or(related);
    if last == target && last_related == related {
        return "0".to_owned();
    }
    let related = last_related.map(key_string).unwrap_or_default();
    format!("2{},{related};", key_string(last))
}

pub(crate) struct EvTask;
impl<E: ScriptEngine> NativeFn<E> for EvTask {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = current_host(cx).and_then(|host| host.borrow().agent.upgrade()) else {
            return Err(cx.error("event task outside a document"));
        };
        let function = cx.arg(0);
        let this = cx.undefined();
        if E::execution_capabilities().pump_from_call && string_arg(cx, 1)? == "checkpoint" {
            perform_from_call::<E>(cx, &agent);
        }
        let _task = EventTask::enter(&agent);
        E::call_from_call(cx, &function, &this, &[])
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<listener::ListenerRealm>("__evListenerRealm", 1)?;
    engine.set_function::<EvAdd>("__evAdd", 4)?;
    engine.set_function::<EvRemove>("__evRemove", 4)?;
    engine.set_function::<EvDispatch>("__evDispatch", 8)?;
    engine.set_function::<EvComposedPath>("__evComposedPath", 1)?;
    engine.set_function::<EvHasNonPassive>("__evHasNonPassive", 3)?;
    engine.set_function::<EvHasListeners>("__evHasListeners", 1)?;
    engine.set_function::<EvNewId>("__evNewId", 0)?;
    engine.set_function::<EvDropObject>("__evDropObject", 1)?;
    engine.set_function::<EvTask>("__evTask", 1)?;
    engine.set_function::<erase::EraseListeners>("__evErase", 1)?;
    engine.set_function::<erase::ListenerNodes>("__evListenerNodes", 1)?;
    Ok(())
}
