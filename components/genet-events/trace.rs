// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;
use std::rc::Rc;

use crate::{
    DispatchOutcome, EventInit, EventPath, Invocation, InvokeResult, Invoker, Owner, Phase,
    Registry, TargetKey, dispatch, dispatch_walk,
};

/// The position of a dispatch or call in one trace's ordered entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TraceId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceCall {
    pub dispatch: TraceId,
    pub owner: Owner,
    pub token: u64,
    pub generation: Option<u64>,
    pub phase: Phase,
    pub current_target: TargetKey,
    pub target: Option<TargetKey>,
    pub passive: bool,
    /// `None` only while the invocation is in progress or after it unwound.
    pub result: Option<InvokeResult>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraceEntry {
    Dispatch {
        action: String,
        target: Option<TargetKey>,
        parent: Option<TraceId>,
    },
    Call(TraceCall),
    Activation {
        dispatch: TraceId,
        target: TargetKey,
    },
    Complete {
        dispatch: TraceId,
        canceled: bool,
        /// A selected default may have been suppressed by cancellation.
        activation_target: Option<TargetKey>,
    },
}

#[derive(Default)]
struct Log {
    entries: Vec<TraceEntry>,
    active_calls: Vec<TraceId>,
}

/// Opt-in event tracing. Share the recorder with nested dispatch entry points
/// to keep their order and parent call in the same log. Invocations run without
/// a borrow of the recorder or registry held by the trace.
#[derive(Clone, Default)]
pub struct DispatchTrace(Rc<RefCell<Log>>);

impl DispatchTrace {
    pub fn entries(&self) -> Vec<TraceEntry> {
        self.0.borrow().entries.clone()
    }

    pub fn dispatch(
        &self,
        registry: &RefCell<Registry>,
        path: EventPath,
        event: &EventInit,
        invoker: &mut dyn Invoker,
    ) -> DispatchOutcome {
        let id = self.begin(&path, event);
        let mut traced = TracedInvoker {
            trace: self,
            id,
            inner: invoker,
        };
        let outcome = dispatch(registry, path, event, &mut traced);
        self.record_completion(id, &outcome);
        outcome
    }

    /// Trace listeners but leave command application and activation to the
    /// caller; it records their completion after the event turn is settled.
    pub fn walk(
        &self,
        registry: &RefCell<Registry>,
        path: EventPath,
        event: &EventInit,
        invoker: &mut dyn Invoker,
    ) -> (TraceId, DispatchOutcome) {
        let id = self.begin(&path, event);
        let mut traced = TracedInvoker { trace: self, id, inner: invoker };
        (id, dispatch_walk(registry, path, event, &mut traced))
    }

    fn begin(&self, path: &EventPath, event: &EventInit) -> TraceId {
        let mut log = self.0.borrow_mut();
        let id = TraceId(log.entries.len());
        let parent = log.active_calls.last().copied();
        log.entries.push(TraceEntry::Dispatch {
            action: event.event_type.clone(),
            target: path.items.first().map(|item| item.target),
            parent,
        });
        id
    }

    pub fn current_call(&self) -> Option<TraceId> {
        self.0.borrow().active_calls.last().copied()
    }

    /// Attribute a raised action to the earlier call whose batch is now
    /// being applied, rather than recording it as a second root dispatch.
    pub fn with_parent_call<R>(&self, parent: TraceId, apply: impl FnOnce() -> R) -> R {
        self.0.borrow_mut().active_calls.push(parent);
        let _active = ActiveCall { trace: self, id: parent };
        apply()
    }

    pub fn record_activation(&self, dispatch: TraceId, target: TargetKey) {
        self.0.borrow_mut().entries.push(TraceEntry::Activation { dispatch, target });
    }

    pub fn record_completion(&self, id: TraceId, outcome: &DispatchOutcome) {
        self.0.borrow_mut().entries.push(TraceEntry::Complete {
            dispatch: id,
            canceled: outcome.canceled,
            activation_target: outcome.activation,
        });
    }
}

struct TracedInvoker<'a> {
    trace: &'a DispatchTrace,
    id: TraceId,
    inner: &'a mut dyn Invoker,
}

struct ActiveCall<'a> {
    trace: &'a DispatchTrace,
    id: TraceId,
}

impl Drop for ActiveCall<'_> {
    fn drop(&mut self) {
        let id = self.trace.0.borrow_mut().active_calls.pop();
        debug_assert_eq!(id, Some(self.id));
    }
}

impl Invoker for TracedInvoker<'_> {
    fn invoke(&mut self, call: Invocation<'_>) -> InvokeResult {
        let record = TraceCall {
            dispatch: self.id,
            owner: call.listener.owner,
            token: call.listener.token,
            generation: self
                .inner
                .listener_generation(call.current_target, call.listener),
            phase: call.phase,
            current_target: call.current_target,
            target: call.target,
            passive: call.in_passive,
            result: None,
        };
        let active = {
            let mut log = self.trace.0.borrow_mut();
            let id = TraceId(log.entries.len());
            log.entries.push(TraceEntry::Call(record));
            log.active_calls.push(id);
            ActiveCall {
                trace: self.trace,
                id,
            }
        };
        let result = self.inner.invoke(call);
        let mut log = self.trace.0.borrow_mut();
        let TraceEntry::Call(record) = &mut log.entries[active.id.0] else {
            unreachable!("active trace call must refer to a call entry")
        };
        record.result = Some(result);
        result
    }

    fn is_activation_target(&mut self, target: &TargetKey) -> bool {
        self.inner.is_activation_target(target)
    }

    fn activate(&mut self, target: &TargetKey) {
        self.trace.record_activation(self.id, *target);
        self.inner.activate(target);
    }
}

#[cfg(test)]
mod tests;
