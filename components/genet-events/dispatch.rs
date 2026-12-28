use std::cell::RefCell;
use std::rc::Rc;

use crate::path::EventPath;
use crate::registry::{Listener, Registry, TargetKey};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Capturing = 1,
    AtTarget = 2,
    Bubbling = 3,
}

#[derive(Clone, Debug)]
pub struct EventInit {
    pub event_type: String,
    pub bubbles: bool,
    pub stop_propagation: bool,
    pub stop_immediate: bool,
    pub canceled: bool,
    pub activation_event: bool,
}

/// Alternate listener name for a trusted input event.
pub fn trusted_fallback(event_type: &str) -> Option<&'static str> {
    (event_type == "wheel").then_some("mousewheel")
}

pub struct Invocation<'a> {
    pub listener: &'a Listener,
    pub dispatch: u64,
    pub current_target: TargetKey,
    pub in_shadow_tree: bool,
    pub target: Option<TargetKey>,
    pub related: Option<TargetKey>,
    pub phase: Phase,
    pub in_passive: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InvokeResult {
    pub stop_propagation: bool,
    pub stop_immediate: bool,
    pub canceled: bool,
}

pub trait Invoker {
    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult;

    /// An older name for the same event, only at targets without a listener for its type.
    fn fallback_type(&self) -> Option<&'static str> {
        None
    }

    fn listener_generation(&self, _target: TargetKey, _listener: &Listener) -> Option<u64> {
        None
    }

    fn is_activation_target(&mut self, _target: &TargetKey) -> bool {
        false
    }

    fn activate(&mut self, _target: &TargetKey) {}
}

#[derive(Clone, Debug)]
pub struct DispatchOutcome {
    pub canceled: bool,
    pub last_target: Option<TargetKey>,
    pub last_related: Option<TargetKey>,
    pub clear_targets: bool,
    pub activation: Option<TargetKey>,
}

pub fn dispatch(
    registry: &RefCell<Registry>,
    path: EventPath,
    event: &EventInit,
    invoker: &mut dyn Invoker,
) -> DispatchOutcome {
    let outcome = dispatch_walk(registry, path, event, invoker);
    if !outcome.canceled {
        if let Some(target) = outcome.activation {
            invoker.activate(&target);
        }
    }
    outcome
}

pub fn dispatch_walk(
    registry: &RefCell<Registry>,
    path: EventPath,
    event: &EventInit,
    invoker: &mut dyn Invoker,
) -> DispatchOutcome {
    let items = Rc::new(path.items);
    let fallback = invoker.fallback_type();
    let mut stop = event.stop_propagation || event.stop_immediate;
    let mut stop_immediate = event.stop_immediate;
    let mut canceled = event.canceled;
    let mut activation = None;
    if event.activation_event {
        for (index, item) in items.iter().enumerate() {
            if index > 0 && !event.bubbles {
                break;
            }
            if matches!(item.target, TargetKey::Node(_)) && invoker.is_activation_target(&item.target) {
                activation = Some(item.target);
                break;
            }
        }
    }
    let dispatch_id = registry.borrow_mut().begin_dispatch(items.clone());
    let count = items.len();
    for pass in [Pass::Capture, Pass::Bubble] {
        for step in 0..count {
            let index = match pass {
                Pass::Capture => count - 1 - step,
                Pass::Bubble => step,
            };
            let item = items[index];
            let phase = if item.adjusted.is_some() {
                Phase::AtTarget
            } else {
                if pass == Pass::Bubble && !event.bubbles {
                    continue;
                }
                match pass {
                    Pass::Capture => Phase::Capturing,
                    Pass::Bubble => Phase::Bubbling,
                }
            };
            if stop {
                continue;
            }
            let target = items[..=index].iter().rev().find_map(|i| i.adjusted);
            registry.borrow_mut().set_current(dispatch_id, Some(item.target));
            let listeners: Vec<_> = registry
                .borrow()
                .listeners(item.target, &event.event_type, fallback)
                .cloned()
                .collect();
            for listener in listeners {
                if listener.is_removed() {
                    continue;
                }
                if listener.capture != (pass == Pass::Capture) {
                    continue;
                }
                if listener.once {
                    registry.borrow_mut().remove_listener(item.target, &listener);
                }
                let result = invoker.invoke(Invocation {
                    listener: &listener,
                    dispatch: dispatch_id,
                    current_target: item.target,
                    in_shadow_tree: item.in_shadow_tree,
                    target,
                    related: item.related,
                    phase,
                    in_passive: listener.passive,
                });
                stop |= result.stop_propagation || result.stop_immediate;
                stop_immediate |= result.stop_immediate;
                canceled |= result.canceled;
                if stop_immediate {
                    break;
                }
            }
        }
    }
    registry.borrow_mut().end_dispatch(dispatch_id);
    let mut places = items.iter().rev();
    DispatchOutcome {
        canceled,
        last_target: items.iter().rev().find_map(|item| item.adjusted),
        last_related: places
            .find(|item| event.bubbles || item.adjusted.is_some())
            .and_then(|item| item.related),
        clear_targets: path.clear_targets,
        activation,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Pass {
    Capture,
    Bubble,
}
