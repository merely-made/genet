#![deny(unsafe_code)]

mod dispatch;
pub mod focus;
pub mod bindings;
mod path;
mod registry;
mod trace;
#[cfg(test)]
mod tests;

pub use dispatch::{
    dispatch, dispatch_walk, trusted_fallback, DispatchOutcome, EventInit, Invocation, InvokeResult,
    Invoker, Phase,
};
pub use path::{build_path, composed_path, EventPath, PathItem, RelatedNode};
pub use registry::{Listener, ListenerSpec, Owner, Registry, TargetKey};
pub use trace::{DispatchTrace, TraceCall, TraceEntry, TraceId};
