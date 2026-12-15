// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Engine-neutral scripting backend contract for genet's scripted tier.
//!
//! Lifted from the Track A (Boa) and Track B (Nova) validation probes — see
//! `design_docs/archive_docs/2026-12-07/2026-05-20_genet_script_engine_plan.md`. The two findings the probes
//! proved are baked into the shape here:
//!
//! - The value surface (`eval`, value→string) and a native-data reflector are
//!   expressible with engine-native types (`JsValue`/`Context`, `Value`/`Agent`,
//!   `EmbedderObject`) fully confined to the backend crates.
//! - Reflector data is recovered by *value extraction* ([`reflector_data`]), not by
//!   invoking a JS method — because Nova's public API can't call a held function, so
//!   the cross-engine bridge has to read native data off a value directly.
//!
//! Backend selection is per-target: **Nova** native (primary), **Boa** on wasm32
//! (Nova is 64-bit-bound, Appendix B). Engines implement these traits; consumers
//! (`genet-scripted-dom`) drive them.

use std::any::Any;
use std::rc::Rc;

mod value;

pub use value::{HostFunction, ScriptValue, ValueEngine, ValueError};

/// JS-opaque native data a reflector carries, bridging a JS object back to the host
/// DOM. Packs a genet `NodeId` (the DOM crate owns the `NodeId` ↔ `u64` mapping;
/// this crate stays DOM-neutral).
pub type ReflectorData = u64;

/// Opaque token for a pending host-created ("deferred") promise. Neutral, like
/// [`ReflectorData`]: the engine keeps the real resolve/reject machinery in its own
/// side table keyed by this token, so the neutral host layer can hold and pass the
/// token across the boundary without naming an engine type.
///
/// This is the async-host bridge. A native callback (`fetch`, `callModel`) mints a
/// pending promise with [`CallCx::new_host_promise`], returns it so JS can `await`,
/// and stashes the token in host state; when the backing Rust future completes, the
/// host calls [`ScriptEngine::settle_host_promise`] and then drains the reaction
/// jobs with [`ScriptEngine::pump_microtasks`]. Without it the trait can only *drain*
/// the job queue ([`pump_microtasks`]), never *create* a promise the host resolves.
///
/// [`pump_microtasks`]: ScriptEngine::pump_microtasks
pub type PromiseToken = u64;

/// An explicit work limit. `Steps` means backend-defined coarse VM work units
/// for `eval_bounded` (Piccolo spends up to 4096 fuel per unit), and completed
/// jobs for `pump`. A job may run arbitrary VM code, so a job count is not an
/// execution limit. Check [`ExecutionCapabilities`] before requiring either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    /// Drain the queue fully (a job storm can hang the caller; use only on trusted
    /// scripts or after their work is known-bounded).
    Unbounded,
    /// Limit coarse VM work units in `eval_bounded`, or completed jobs in `pump`.
    Steps(u64),
}

/// Enforceable script limits advertised by a backend. Worker cancellation also
/// requires interrupting callbacks and running jobs; these flags do not imply it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExecutionCapabilities {
    pub bounded_eval_vm: bool,
    pub bounded_pump_jobs: bool,
    pub bounded_pump_vm: bool,
    /// [`ScriptEngine::pump_microtasks_from_call`] drains the job queue from
    /// inside a native call.
    pub pump_from_call: bool,
}

/// A required VM evaluation limit cannot silently fall back to plain `eval`.
#[derive(Debug)]
pub enum BoundedEvalError<E> {
    Unsupported,
    Engine(E),
}

/// Why [`ScriptEngine::install_webassembly`] or
/// [`ScriptEngine::set_webassembly_fuel`] refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmInstallError {
    /// This backend, or this build of it, has no WebAssembly (the trait default).
    Unsupported,
    /// The install failed; the engine's description of why.
    Engine(String),
}

/// The result of a [`ScriptEngine::pump`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PumpOutcome {
    /// The queue drained; no pending microtask work remains.
    Quiescent,
    /// The [`Budget`] was exhausted with work still pending. Call `pump` again to make
    /// more progress (a runaway script keeps returning this, which is how the caller
    /// detects and abandons it).
    Pending,
    /// The backend cannot honor a requested bound. Nothing was pumped.
    UnsupportedBound,
}

/// The VM boundary at which execution stopped. Hosts can use this without
/// interpreting an exception's display text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionPhase {
    Parse,
    Load,
    Resolution,
    Runtime,
}

/// The native brand of a thrown ECMAScript Error object. An arbitrary thrown
/// object has no native error brand, even if it supplies `name` or `constructor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeErrorKind {
    Error,
    AggregateError,
    EvalError,
    RangeError,
    ReferenceError,
    SyntaxError,
    TypeError,
    URIError,
}

impl NativeErrorKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::AggregateError => "AggregateError",
            Self::EvalError => "EvalError",
            Self::RangeError => "RangeError",
            Self::ReferenceError => "ReferenceError",
            Self::SyntaxError => "SyntaxError",
            Self::TypeError => "TypeError",
            Self::URIError => "URIError",
        }
    }
}

/// A diagnostic execution result. `Pending` means evaluation has not settled;
/// it must not be mistaken for a completed module or a thrown exception.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionObservation {
    Completed,
    Failed {
        phase: ExecutionPhase,
        native_error: Option<NativeErrorKind>,
    },
    Pending,
    Unsupported,
}

/// Diagnostic outcome and the exact thrown value, retained together so a host
/// can check an identity it owns without reading mutable error properties.
pub struct ObservedExecution<V> {
    pub observation: ExecutionObservation,
    pub thrown: Option<V>,
}

impl<V> From<ExecutionObservation> for ObservedExecution<V> {
    fn from(observation: ExecutionObservation) -> Self {
        Self { observation, thrown: None }
    }
}

/// A module evaluation can outlive its initial call. The retained handle is
/// an engine value so the host can drive jobs and inspect its final result.
pub enum ModuleObservation<V> {
    Final(ObservedExecution<V>),
    Pending(V),
}

/// Opaque, engine-assigned identity for a **realm** inside one engine instance.
///
/// A realm is ECMAScript's unit of global object + intrinsics. HTML gives one
/// realm to each browsing context and one *agent* (one event loop, one heap) to
/// a group of same-origin-domain contexts that can reach each other
/// synchronously. That is why a child frame is a second realm rather than a
/// second engine: two engine instances are two agents, and this stack's
/// cross-instance boundary marshals strings, which cannot carry the object
/// identity `iframe.contentWindow.document.getElementById(x)` requires.
///
/// Ids are per-engine and are not reused while the realm is live. Values are
/// **agent-wide**, not realm-scoped: a [`ScriptEngine::Value`] obtained from one
/// realm is an ordinary reference usable in another realm of the same engine, so
/// "hold a handle to another realm's objects" needs no marshalling API — see
/// [`realm_global`](ScriptEngine::realm_global).
pub type RealmId = u32;

/// The realm every engine has from [`ScriptEngine::new`]: the agent's initial
/// realm, and the one every non-realm-suffixed method on the trait acts on.
pub const MAIN_REALM: RealmId = 0;

/// Why a realm operation could not be performed.
///
/// Deliberately **not** `ScriptEngine::Error`: the defaults below have to be
/// constructible without an engine, and a backend that cannot do a piece must be
/// able to say so precisely rather than approximate it. A refusal recorded here
/// is a fact about the backend, not a runtime failure to retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealmError {
    /// This backend has no realm concept at all (the trait default).
    Unsupported,
    /// This backend has realms but cannot perform *this* operation, with the
    /// exact reason. Used where an engine's own API forbids the shape rather
    /// than where the operation merely failed.
    Refused(&'static str),
    /// The id does not name a live realm of this engine.
    NoSuchRealm(RealmId),
    /// The engine raised an error; its `describe_error` rendering.
    Engine(String),
}

impl core::fmt::Display for RealmError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unsupported => write!(f, "this backend has no realms"),
            Self::Refused(why) => write!(f, "realm operation refused: {why}"),
            Self::NoSuchRealm(id) => write!(f, "no such realm: {id}"),
            Self::Engine(msg) => write!(f, "engine error: {msg}"),
        }
    }
}

/// Host state shared with native callbacks. A refcounted `Any` the host downcasts
/// (typically `Rc<RefCell<…>>` over the live DOM). Engine-neutral: each backend
/// stashes it in its own host-defined-data slot (Nova realm `[[HostDefined]]`, Boa
/// `Context` host data), never a `thread_local`. The host reaches it inside a
/// callback via [`CallCx::host_data`].
pub type HostData = Rc<dyn Any>;

/// A JavaScript VM instance. Engine-native value/context/callback types deliberately
/// do **not** appear on this trait — they live inside each backend crate.
/// The traps a [`WindowProxy`][ScriptEngine::new_window_proxy_in_realm] handler
/// resolves lazily. Every essential internal method an HTML `WindowProxy`
/// overrides, which is all of them except `[[Call]]` and `[[Construct]]` - a
/// `Window` is not callable.
pub const WINDOW_PROXY_TRAPS: [&str; 11] = [
    "get",
    "set",
    "has",
    "deleteProperty",
    "ownKeys",
    "getOwnPropertyDescriptor",
    "defineProperty",
    "getPrototypeOf",
    "setPrototypeOf",
    "isExtensible",
    "preventExtensions",
];

/// Where a `WindowProxy`'s shadow object carries the realm of the script that
/// is touching the proxy right now. Each of the eleven native trap getters
/// stamps it on the way in: a `Proxy`'s internal methods do not switch realms,
/// so the getter runs in the accessing script's realm, and that is the only
/// moment the identity of the asker is available. The JavaScript handler reads
/// it first thing, and nothing runs between the getter and the trap call.
pub const WINDOW_PROXY_ACCESS_SLOT: &str = "__windowProxyAccess";

/// Where a `WindowProxy`'s shadow object carries the JavaScript handler object
/// the native traps forward to. The runtime defines it during the realm's
/// window-proxy bootstrap; before that the property is absent and the proxy is
/// transparent to the shadow, which is why nothing but that bootstrap may run
/// in the window between installing the proxy and installing the handler.
pub const WINDOW_PROXY_HANDLER_SLOT: &str = "__windowProxyHandler";

/// Where a `WindowProxy`'s native handler carries the shadow object it reads
/// [`WINDOW_PROXY_HANDLER_SLOT`] from, and where the realm's global object
/// carries that same shadow until the runtime's bootstrap takes it. The native
/// handler is never exposed to script; this is how a captureless native
/// accessor finds its way back.
pub const WINDOW_PROXY_TARGET_SLOT: &str = "__windowProxyTarget";

pub trait ScriptEngine: Sized {
    /// Whether all supported native function registration paths define writable,
    /// non-enumerable, configurable own properties and reject conflicting definitions.
    const NATIVE_FUNCTIONS_USE_BUILTIN_DESCRIPTOR: bool = false;

    /// Identifies a concrete native worker helper backend, when available.
    /// An absent identity cannot be used with a killable worker helper.
    fn native_worker_backend() -> Option<&'static str> {
        None
    }
    /// Limits this backend can enforce. Defaults to no bounded execution.
    fn execution_capabilities() -> ExecutionCapabilities {
        ExecutionCapabilities::default()
    }
    /// A handle to a JS value. For engines whose values are GC-scoped (Nova), this is
    /// a *rooted* handle so it can be held across calls; for others it is the native
    /// value type (Boa `JsValue`).
    type Value: 'static;
    type Error: core::fmt::Debug;

    /// The per-call context a native callback receives ([`CallCx`]). It is a
    /// separate surface from `&mut Self` because, inside a callback, the VM is
    /// mid-execution (Nova: holding an `Agent` + `GcScope`), so the full engine
    /// API is not reachable. Carries one lifetime; backends with multi-lifetime
    /// internals (Nova's `GcScope`) collapse them onto it.
    type CallCx<'a>: CallCx<Value = Self::Value, Error = Self::Error>
    where
        Self: 'a;

    /// Construct a fresh engine with an empty global scope.
    fn new() -> Result<Self, Self::Error>;

    /// Evaluate `source` in the global scope, returning its completion value.
    fn eval(&mut self, source: &str) -> Result<Self::Value, Self::Error>;

    /// Parse and evaluate a script with phase and native error-brand evidence.
    /// Backends that cannot expose that evidence must refuse explicitly.
    fn observe_script(&mut self, _realm: RealmId, _source: &str) -> ObservedExecution<Self::Value> {
        ExecutionObservation::Unsupported.into()
    }

    /// Invoke a retained callable directly from the host. The function enters its
    /// own creation realm; values must belong to this engine. Thrown exceptions
    /// are rendered as host errors, unlike the exception-preserving callback API.
    fn call_function(
        &mut self,
        _function: &Self::Value,
        _this: &Self::Value,
        _args: &[Self::Value],
    ) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Create a rooted string argument for a host call without evaluating source.
    /// A backend without retained callable support may refuse this operation.
    fn host_string(&mut self, _value: &str) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Evaluate `source` as an ECMAScript **module** (module scope, strict mode,
    /// `import` / `export`), driving its load → link → evaluate to completion.
    ///
    /// `base_url` resolves the entry's imports. For fetched entries this is
    /// their redirect-final URL; inline entries use the document base.
    /// `resolve` is the host module resolver: given an import
    /// `(specifier, referrer_url)` it returns the imported module's
    /// `(resolved_url, source)`, or `None` if it cannot be resolved/fetched — the
    /// seam through which the host (which owns the fetcher) supplies dependency
    /// source on demand. The engine keys its module cache on `resolved_url`.
    ///
    /// Returns `Ok(Some(value))` on success, `Err` if the module (or a dependency)
    /// throws or fails to load, and `Ok(None)` when this backend does not support
    /// module evaluation — the default, so a backend without module support (or one
    /// that has not wired it yet) degrades gracefully rather than failing to compile.
    fn eval_module(
        &mut self,
        _source: &str,
        _base_url: &str,
        _resolve: &mut dyn FnMut(&str, &str) -> Option<(String, String)>,
    ) -> Result<Option<Self::Value>, Self::Error> {
        Ok(None)
    }

    /// Load, link and evaluate a module with phase and native error-brand
    /// evidence. A pending evaluation is reported separately from success.
    fn observe_module(
        &mut self,
        _realm: RealmId,
        _source: &str,
        _base_url: &str,
        _resolve: &mut dyn FnMut(&str, &str) -> Option<(String, String)>,
    ) -> ModuleObservation<Self::Value> {
        ModuleObservation::Final(ExecutionObservation::Unsupported.into())
    }

    /// Inspect a previously pending module evaluation after the host drives
    /// the event loop. The handle came from `observe_module` on this engine.
    fn poll_module(&mut self, _pending: &Self::Value) -> ObservedExecution<Self::Value> {
        ExecutionObservation::Unsupported.into()
    }

    /// Install an owned module resolver for imports triggered by later jobs.
    /// Unlike the borrowed callback passed to `observe_module`, this remains
    /// available until replaced or the engine is dropped.
    fn set_owned_module_resolver(
        &mut self,
        _resolve: Option<Box<dyn FnMut(&str, &str) -> Option<(String, String)>>>,
    ) -> bool {
        false
    }

    /// [`eval_module`](Self::eval_module), in `realm` rather than the agent's
    /// bootstrap realm.
    ///
    /// A module script belongs to the document that declared it, and the
    /// top-level browsing context's document has a realm of its own, so "the
    /// bootstrap realm" is no longer the answer for any `<script type=module>`.
    /// `entry_identity` is `Some(final_url)` for a fetched entry and `None`
    /// for an inline entry. The latter still uses `base_url` for resolving its
    /// imports, but must not alias a fetched module at that URL in the cache.
    /// Backends without per-realm module support refuse explicitly.
    fn eval_module_in_realm(
        &mut self,
        realm: RealmId,
        source: &str,
        base_url: &str,
        entry_identity: Option<&str>,
        resolve: &mut dyn FnMut(&str, &str) -> Option<(String, String)>,
    ) -> Result<Option<Self::Value>, RealmError> {
        let _ = (realm, source, base_url, entry_identity, resolve);
        Err(RealmError::Unsupported)
    }

    /// Evaluate with a required backend-defined VM-work limit. Unsupported backends refuse
    /// before running source. `Unbounded` explicitly opts into ordinary eval.
    fn eval_bounded(
        &mut self,
        source: &str,
        budget: Budget,
    ) -> Result<Self::Value, BoundedEvalError<Self::Error>> {
        match budget {
            Budget::Unbounded => self.eval(source).map_err(BoundedEvalError::Engine),
            Budget::Steps(_) => Err(BoundedEvalError::Unsupported),
        }
    }

    /// Give `realm`'s global a `WebAssembly` object. Every realm shares the
    /// engine's one wasm store and fuel. Backends without it, or built without
    /// it, refuse with [`WasmInstallError::Unsupported`].
    fn install_webassembly(&mut self, realm: RealmId) -> Result<(), WasmInstallError> {
        let _ = realm;
        Err(WasmInstallError::Unsupported)
    }

    /// [`install_webassembly`](Self::install_webassembly) on the active native
    /// callback's realm, for realms made inside a callback. Fuel is untouched.
    fn install_webassembly_from_call(_cx: &mut Self::CallCx<'_>) -> Result<(), WasmInstallError> {
        Err(WasmInstallError::Unsupported)
    }

    /// Bound the wasm work the whole engine does (`None` is unbounded, the
    /// state after install). Installing in a later realm keeps the setting.
    fn set_webassembly_fuel(&mut self, fuel: Option<u64>) -> Result<(), WasmInstallError> {
        let _ = fuel;
        Err(WasmInstallError::Unsupported)
    }

    /// Coerce a value to a Rust string (`ToString`).
    fn value_to_string(&mut self, value: &Self::Value) -> Result<String, Self::Error>;

    /// Render an error to a diagnostic string — the thrown value's `toString`, e.g.
    /// `"TypeError: …"`. The test262 runner uses it to match a `negative:` test's
    /// expected error type. The default uses `Debug`; a backend whose `Error` is
    /// opaque (Boa's `JsError`) overrides it to stringify through the engine.
    fn describe_error(&mut self, error: &Self::Error) -> String {
        format!("{error:?}")
    }

    /// Define `name` on the global object with `value`. The primitive the host
    /// (runtime layer) installs globals from: reflectors (`node`), and later the
    /// browser host objects (`self`, `document`, `addEventListener`, …). Native
    /// callbacks ride a separate primitive (see the plan's `new_function`), because
    /// how a callback reaches host state is engine-specific.
    fn set_global(&mut self, name: &str, value: &Self::Value) -> Result<(), Self::Error>;

    /// Stash host state reachable from native callbacks via [`CallCx::host_data`].
    /// Replaces an existing slot of the same shape; the host is expected to set it
    /// once before running script.
    fn set_host_data(&mut self, data: HostData);

    /// Supply the Unix-epoch milliseconds ECMAScript `Date` reads, so it
    /// follows the host's shared clock. A backend without the hook keeps its
    /// own wall clock.
    fn set_date_source(&mut self, _source: std::rc::Rc<dyn Fn() -> f64>) {}

    /// Install `name` on the global as a native function backed by `F`, with arity
    /// `length`. `F` is a zero-sized type, not a closure: both backends register a
    /// bare `fn` pointer (Nova `RegularFn`, Boa `NativeFunctionPointer`), so the
    /// callback is monomorphized per `F` (a distinct trampoline) and captures
    /// nothing. State reaches the callback through [`CallCx::host_data`] and the
    /// reflector arguments, not captures.
    fn set_function<F: NativeFn<Self>>(
        &mut self,
        name: &str,
        length: usize,
    ) -> Result<(), Self::Error>;

    /// Run pending microtasks. `Steps(n)` requests a completed-job count limit,
    /// not a bound on VM execution inside a job. A backend that cannot count
    /// jobs returns `UnsupportedBound` before running any. `Unbounded` opts into
    /// a full checkpoint. A job that throws is an unhandled rejection and does not
    /// surface here; an error that cannot be thrown at all (an engine limit such as
    /// stack exhaustion) is kept for [`take_pump_error`], never dropped.
    ///
    /// [`take_pump_error`]: ScriptEngine::take_pump_error
    fn pump(&mut self, budget: Budget) -> PumpOutcome;

    /// Take the first uncatchable error a job (or module evaluation) raised since the
    /// last call, as a one-line description. A backend whose queue survives a failing
    /// job and reports nothing returns `None`. The host reports it as a script error:
    /// it is how a job lost to an engine limit stays visible.
    fn take_pump_error(&mut self) -> Option<String> {
        None
    }

    /// Drain pending microtasks to quiescence by explicitly choosing unbounded
    /// work. A counted-job pump cannot stop a job that spins inside the VM.
    ///
    /// [`pump`]: ScriptEngine::pump
    fn pump_microtasks(&mut self) {
        let _ = self.pump(Budget::Unbounded);
    }

    /// Mint a pending ("deferred") promise at the engine level: the between-tasks
    /// mirror of [`CallCx::new_host_promise`], for a promise the host installs (as a
    /// global, say) before running script. Returns the JS promise value and a
    /// [`PromiseToken`] to settle it later with [`settle_host_promise`].
    ///
    /// [`settle_host_promise`]: ScriptEngine::settle_host_promise
    fn new_host_promise(&mut self) -> Result<(Self::Value, PromiseToken), Self::Error>;

    /// Settle a pending host promise: resolve it with `Ok(value)` or reject it with
    /// `Err(error)`. This enqueues the promise's reaction jobs but does not run them;
    /// the host drains them with [`pump_microtasks`]. The token is consumed: a token
    /// not in the table (already settled, or never minted here) is a silent no-op, so
    /// double-settle is safe. The async-host bridge's resolving half — call it when
    /// the Rust future behind a [`new_host_promise`] completes.
    ///
    /// [`pump_microtasks`]: ScriptEngine::pump_microtasks
    /// [`new_host_promise`]: ScriptEngine::new_host_promise
    fn settle_host_promise(
        &mut self,
        token: PromiseToken,
        outcome: Result<&Self::Value, &Self::Value>,
    ) -> Result<(), Self::Error>;

    /// Report the reflectors whose JS objects have been collected since the last
    /// call, returning their [`ReflectorData`] and forgetting them from the
    /// canonical-reflector cache. The host drains this at the same cadence as
    /// [`pump_microtasks`] and unpins each returned id from its reflector-pin
    /// table, so a detached ("orphaned") node whose last JS reference has died
    /// becomes collectable (the prerequisite for the gc-arena refit, G3).
    ///
    /// The **default is the fallback / epoch-pin mode**: it reports nothing, so
    /// reflector-held ids stay pinned until document teardown. That is today's
    /// behavior and the correct mode for a backend whose GC cannot report object
    /// deaths; navigation-bounded documents lose nothing by it. A backend that
    /// *can* observe deaths (a weakly-held canonical cache) overrides this.
    ///
    /// [`pump_microtasks`]: ScriptEngine::pump_microtasks
    fn drain_dead_reflectors(&mut self) -> Vec<ReflectorData> {
        Vec::new()
    }

    /// Force a full collection of the engine heap, so that
    /// [`drain_dead_reflectors`](Self::drain_dead_reflectors) can observe the deaths of
    /// reflector wrappers script no longer references. The runtime calls this at the GC
    /// tick (`Runtime::collect_garbage`) — a deliberate, not-per-microtask cadence —
    /// immediately before draining. The default is a no-op: an engine in the epoch-pin
    /// fallback (whose drain reports nothing), or one whose GC cannot be forced, loses
    /// nothing by it. A backend with real death-reporting overrides this to drive its
    /// collector, so a just-orphaned node is reaped that same tick (the gc-arena soak's
    /// frame-cadence contract).
    fn force_gc(&mut self) {}

    /// Every [`ReflectorData`] whose canonical-reflector cache entry currently
    /// has a live target — the set of reflector objects that can be rooted without
    /// minting a replacement. Dead weak entries remain cached until
    /// [`drain_dead_reflectors`] reports and removes them. The opaque-root policy
    /// iterates this live inventory at the GC tick to decide which reflectors the
    /// host roots (see [`root_reflectors`]). Order is unspecified. Default empty:
    /// a backend with no cache has nothing to police.
    ///
    /// [`root_reflectors`]: ScriptEngine::root_reflectors
    fn minted_reflectors(&mut self) -> Vec<ReflectorData> {
        Vec::new()
    }

    /// Take a **strong** engine root on each named reflector, so the collector
    /// cannot take it while the root is held; minting the reflector if the cache
    /// has no live entry. Idempotent per id.
    ///
    /// This is the engine half of the opaque-root policy (see the
    /// reflector-identity plan). The host pin table pins the *node*; nothing
    /// pinned the *reflector*, so the (reflector, wrapper) pair was collectable
    /// while the node was still attached to a live document, and the next handoff
    /// minted a blank wrapper in place of the one carrying the node's listeners
    /// and other JS-side state. A platform object retains its associated realm, so a reachable node's
    /// wrapper identity must be stable
    /// across collections; a rooted reflector is what makes it so.
    ///
    /// [`drain_dead_reflectors`] must never report a rooted id.
    ///
    /// [`drain_dead_reflectors`]: ScriptEngine::drain_dead_reflectors
    fn root_reflectors(&mut self, _data: &[ReflectorData]) {}

    /// Release the roots taken by [`root_reflectors`](Self::root_reflectors). Each
    /// reflector becomes collectable again once script drops its own references,
    /// and `drain_dead_reflectors` resumes reporting its death. Idempotent.
    fn unroot_reflectors(&mut self, _data: &[ReflectorData]) {}

    /// How many reflectors are currently held by an engine root. A diagnostic
    /// readout, not a control: the gc-arena soak asserts on it (live wrappers stay
    /// bounded by the reachable touched nodes) and the reflector-identity
    /// regression tests assert the root is actually taken and actually released.
    /// Default 0 — a backend with no rooting.
    fn rooted_reflector_count(&mut self) -> usize {
        0
    }

    /// Realm-scoped counterpart of [`Self::minted_reflectors`]. Only live
    /// canonical reflector targets are returned; dead weak entries remain for
    /// [`Self::drain_dead_reflectors_in_realm`]. IDs identify that realm's
    /// canonical reflectors, independently of current storage ownership.
    fn minted_reflectors_in_realm(
        &mut self,
        realm: RealmId,
    ) -> Result<Vec<ReflectorData>, RealmError> {
        if realm == MAIN_REALM {
            Ok(self.minted_reflectors())
        } else {
            Err(RealmError::Unsupported)
        }
    }

    /// Realm-scoped counterpart of [`Self::root_reflectors`]. IDs identify that realm's canonical reflectors, independently of current storage ownership.
    fn root_reflectors_in_realm(
        &mut self,
        realm: RealmId,
        data: &[ReflectorData],
    ) -> Result<(), RealmError> {
        if realm == MAIN_REALM {
            Ok(self.root_reflectors(data))
        } else {
            Err(RealmError::Unsupported)
        }
    }

    /// Realm-scoped counterpart of [`Self::unroot_reflectors`]. IDs identify that realm's canonical reflectors, independently of current storage ownership.
    fn unroot_reflectors_in_realm(
        &mut self,
        realm: RealmId,
        data: &[ReflectorData],
    ) -> Result<(), RealmError> {
        if realm == MAIN_REALM {
            Ok(self.unroot_reflectors(data))
        } else {
            Err(RealmError::Unsupported)
        }
    }

    /// Realm-scoped counterpart of [`Self::rooted_reflector_count`]. IDs identify that realm's canonical reflectors, independently of current storage ownership.
    fn rooted_reflector_count_in_realm(&mut self, realm: RealmId) -> Result<usize, RealmError> {
        if realm == MAIN_REALM {
            Ok(self.rooted_reflector_count())
        } else {
            Err(RealmError::Unsupported)
        }
    }

    /// Realm-scoped counterpart of [`Self::drain_dead_reflectors`]. IDs identify that realm's canonical reflectors, independently of current storage ownership.
    fn drain_dead_reflectors_in_realm(
        &mut self,
        realm: RealmId,
    ) -> Result<Vec<ReflectorData>, RealmError> {
        if realm == MAIN_REALM {
            Ok(self.drain_dead_reflectors())
        } else {
            Err(RealmError::Unsupported)
        }
    }

    // ---- Realms ------------------------------------------------------------
    //
    // One engine instance is one **agent**: one heap, one event loop, one
    // microtask queue, one job of `pump`. A realm inside it is one global object
    // and one set of intrinsics. HTML's same-origin frame tree is exactly that
    // shape — shared agent, one realm per browsing context — and it is the only
    // shape in which a parent's `iframe.contentWindow.document.getElementById(x)`
    // can return the node the child's own script sees, because both sides then
    // hold ordinary references into one heap.
    //
    // Every method here defaults to [`RealmError::Unsupported`]. A backend
    // without realms therefore compiles unchanged and *says so* when asked,
    // rather than silently answering from the main realm — which would convert
    // a missing feature into a plausible wrong answer.

    /// Create and initialize a realm synchronously inside a native callback.
    /// Installation runs with the child's execution context active. The parent
    /// callback resumes afterwards; returned values remain ordinary heap references.
    fn create_realm_from_call(
        _cx: &mut Self::CallCx<'_>,
        _data: HostData,
        _initialize: impl for<'a> FnOnce(&mut Self::CallCx<'a>) -> Result<(), RealmError>,
    ) -> Result<RealmId, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Evaluate in the active native callback's realm, including during initialization.
    fn eval_from_call(
        _cx: &mut Self::CallCx<'_>,
        _source: &str,
    ) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Install a native function in the active callback's realm.
    fn set_function_from_call<F: NativeFn<Self>>(
        _cx: &mut Self::CallCx<'_>,
        _name: &str,
        _length: usize,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Evaluate a script in another live realm during a native callback.
    /// Script execution enters the target realm and restores the caller afterwards.
    fn eval_in_realm_from_call(
        _cx: &mut Self::CallCx<'_>,
        _realm: RealmId,
        _source: &str,
    ) -> Result<Self::Value, Self::Error> {
        Err(_cx.error("realm operation is unsupported"))
    }

    /// Call an engine function without publishing its arguments on a global.
    /// JavaScript exceptions retain their thrown value when returned by the native callback.
    fn call_from_call(
        _cx: &mut Self::CallCx<'_>,
        _function: &Self::Value,
        _this: &Self::Value,
        _args: &[Self::Value],
    ) -> Result<Self::Value, Self::Error> {
        Err(_cx.error("realm operation is unsupported"))
    }

    /// Run the job queue to quiescence from inside a native call: HTML's
    /// "clean up after running script" when only the host's own frames are left
    /// on the stack (a listener of an event dispatched from a task has
    /// returned). Returns the first uncatchable job error, as
    /// [`take_pump_error`](ScriptEngine::take_pump_error) would. A backend that
    /// sets [`ExecutionCapabilities::pump_from_call`] overrides this.
    fn pump_microtasks_from_call(_cx: &mut Self::CallCx<'_>) -> Result<Option<String>, RealmError> {
        Err(RealmError::Refused("this backend cannot drain its job queue from a native call"))
    }

    /// Fetch an existing realm's actual global while inside a native callback.
    fn realm_global_from_call(
        _cx: &mut Self::CallCx<'_>,
        _realm: RealmId,
    ) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Discard a live realm from inside a native callback, making its global
    /// and intrinsics collectable. This is the browsing-context teardown path:
    /// the host has already unloaded the document and unregistered its state,
    /// and asks the engine to release the realm without unwinding to the outer
    /// [`discard_realm`](Self::discard_realm) entry. Refuses [`MAIN_REALM`] and
    /// the callback's own current realm - a realm cannot free the frame it is
    /// running in.
    fn discard_realm_from_call(
        _cx: &mut Self::CallCx<'_>,
        _realm: RealmId,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Install a value in the current callback realm's global object.
    fn set_global_from_call(
        _cx: &mut Self::CallCx<'_>,
        _name: &str,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Finish the global-`this` initialization of the realm `cx` is currently
    /// in, installing `value` as that realm's global `this`.
    ///
    /// Realm creation is in two halves on both engines. The first is a hook
    /// that runs *during* creation, which is too early for a global `this`
    /// that has to be built with a live engine - HTML's `WindowProxy` is
    /// exactly that, because its traps forward to whichever `Window` the
    /// browsing context currently holds. This is the second half, and the host
    /// calls it as soon as the realm exists.
    ///
    /// It is an initialization, not a setter. A backend refuses it once the
    /// realm's global `this` is fixed, which happens on the first successful
    /// call and on the first time any code runs in the realm, whichever comes
    /// first: after that, a call frame may already have cached the `this` it
    /// was entered with and running script may hold the original object, so a
    /// swap would leave the realm incoherent rather than re-pointed. Callers
    /// must therefore run it before any authored script.
    ///
    /// Within that window the realm's `globalThis` binding, the `this` of
    /// global code and the substituted `this` of a sloppy-mode call all
    /// resolve to `value`. The global *object* is unchanged: `var` bindings,
    /// and everything the host installed with
    /// [`set_global_from_call`](Self::set_global_from_call), still land on it,
    /// and the proxy forwards to it.
    fn finish_global_this_from_call(
        _cx: &mut Self::CallCx<'_>,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Whether this backend can create realms at all. Cheap to ask, so a host
    /// can choose a degraded path before it starts building one.
    fn supports_realms(&self) -> bool {
        false
    }

    /// Create a fresh realm inside this engine: its own global object and its
    /// own intrinsics, sharing the engine's heap, job queue and host hooks.
    fn create_realm(&mut self) -> Result<RealmId, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Drop a realm created by [`create_realm`](Self::create_realm), making its
    /// global and intrinsics collectable. [`MAIN_REALM`] cannot be discarded.
    fn discard_realm(&mut self, _realm: RealmId) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Evaluate `source` in `realm`'s global scope. The realm-scoped
    /// [`eval`](Self::eval); the returned value is usable from any realm of this
    /// engine.
    fn eval_in_realm(&mut self, _realm: RealmId, _source: &str) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// `realm`'s global object, as a value the caller may hold and hand to
    /// another realm. This is the primitive `contentWindow` is built from: a
    /// same-origin parent receives the child's actual global, not a copy.
    fn realm_global(&mut self, _realm: RealmId) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// [`new_window_proxy_in_realm`](Self::new_window_proxy_in_realm), over the
    /// global object of the realm `cx` is currently in. This is the entry a
    /// child browsing context uses, because its realm is created inside a
    /// callback and never exists outside one until it is finished.
    fn new_window_proxy_from_call(_cx: &mut Self::CallCx<'_>) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Build the `WindowProxy` for the browsing context whose current realm is
    /// `realm`, over that realm's global object.
    ///
    /// The object comes back before any script has run in the realm, which is
    /// the whole point: HTML's `WindowProxy` is the identity a parent takes
    /// when it reads `contentWindow`, and it has to exist and be the realm's
    /// global `this` from the realm's first instruction. Its behaviour does
    /// not have to exist that early, and cannot: the semantics are written in
    /// the runtime's own JavaScript, which has not been evaluated yet.
    ///
    /// So the traps are resolved on each use rather than captured. The handler
    /// this builds is an ordinary object whose trap properties are native
    /// accessors; each one reads the global object's
    /// [`WINDOW_PROXY_HANDLER_SLOT`] and answers with the same-named property
    /// of whatever it finds. Until the runtime installs a handler there every
    /// trap reads back `undefined`, which is an absent trap - so the proxy is
    /// exactly its target, and the bootstrap that runs through it lands on the
    /// global object as if the proxy were not there. From the moment the slot
    /// is filled, every operation goes to the installed handler.
    ///
    /// The `[[ProxyTarget]]` is a small shadow object built here alongside the
    /// proxy, and stays that object for the proxy's life. It is deliberately
    /// *not* the realm's global object: a navigation replaces the realm, the
    /// installed handler forwards to whichever `Window` the context holds now,
    /// and the shadow carries only the mirrors a `Proxy`'s invariants demand.
    /// Nothing then retains the outgoing realm, so it can be discarded.
    ///
    /// The shadow is published on `realm`'s global object under
    /// [`WINDOW_PROXY_TARGET_SLOT`], which is how the runtime's own bootstrap -
    /// the only code that runs before the proxy has a handler - reaches it. The
    /// bootstrap deletes the slot once it has.
    fn new_window_proxy_in_realm(&mut self, _realm: RealmId) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    /// [`finish_global_this_from_call`](Self::finish_global_this_from_call), as
    /// an outer entry. This is how the top-level realm - which no callback
    /// creates - receives its `WindowProxy`.
    fn finish_global_this_in_realm(
        &mut self,
        _realm: RealmId,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// [`set_global`](Self::set_global), scoped to `realm`.
    fn set_global_in_realm(
        &mut self,
        _realm: RealmId,
        _name: &str,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// [`set_function`](Self::set_function), scoped to `realm`. The same
    /// captures-free trampoline; only the global it lands on differs.
    fn set_function_in_realm<F: NativeFn<Self>>(
        &mut self,
        _realm: RealmId,
        _name: &str,
        _length: usize,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// [`set_host_data`](Self::set_host_data), scoped to `realm`.
    ///
    /// This is what makes a per-realm host surface possible **without** rekeying
    /// the host's own state: a child realm gets its own [`HostData`], so every
    /// native sink that reaches state through [`CallCx::host_data`] lands on the
    /// child's document, history and markup with no call-site change. The realm
    /// is the key, and the engine already knows which realm it is in.
    fn set_host_data_in_realm(
        &mut self,
        _realm: RealmId,
        _data: HostData,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }
}

/// Engines that can clone an idle VM heap into a fresh, independently-owned
/// runtime image.
///
/// This is a throughput hook for harness/runtime pools. It is intentionally
/// optional: backends without precise heap cloning keep using `ScriptEngine::new`.
pub trait ScriptEngineSnapshot: ScriptEngine {
    /// Clone the current idle engine state.
    ///
    /// The clone must receive fresh host-owned state before script runs. Backends
    /// should return an error if pending host jobs or active execution make the
    /// snapshot unsafe.
    fn snapshot_clone(&mut self) -> Result<Self, Self::Error>;
}

/// A native (Rust) callback exposed to JS, implemented by a zero-sized type so the
/// backend can monomorphize a captures-free trampoline per callback. Written once
/// against [`CallCx`]; the same `impl` drives every backend.
pub trait NativeFn<E: ScriptEngine> {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error>;
}

/// What a native callback can do while the VM is mid-call: read its arguments,
/// reach host state, convert and build values. Distinct from [`ScriptEngine`]
/// because the full engine is not reachable from inside a call.
pub trait CallCx {
    type Value;
    type Error;

    /// Construct a native error from a host failure. This is distinct from a
    /// platform DOMException, which bindings construct with its specified name.
    fn error(&mut self, message: &str) -> Self::Error;

    /// The `i`th argument, or undefined if absent.
    fn arg(&mut self, i: usize) -> Self::Value;

    /// Create the host proxy for `document.all`, carrying the legacy `[[IsHTMLDDA]]` slot.
    fn make_html_dda_proxy(
        &mut self,
        _target: &Self::Value,
        _handler: &Self::Value,
    ) -> Result<Self::Value, Self::Error> {
        Ok(self.undefined())
    }

    /// Create the native `NodeList.prototype.length` getter over the host's
    /// shared WeakMap. A missing entry rejects the receiver, a number is the
    /// snapshot length, and a live entry is passed to `live_length`.
    fn make_node_list_length_getter(
        &mut self,
        _backing: &Self::Value,
        _live_length: &Self::Value,
    ) -> Result<Self::Value, Self::Error> {
        Ok(self.undefined())
    }

    /// Host state set by [`ScriptEngine::set_host_data`], or `None` if unset.
    fn host_data(&self) -> Option<HostData>;

    /// Coerce a value to a Rust string (`ToString`).
    fn value_to_string(&mut self, value: &Self::Value) -> Result<String, Self::Error>;

    /// Web IDL DOMString conversion, preserving individual UTF-16 code units.
    /// Scalar-only script languages use their native string projection.
    fn value_to_dom_string(&mut self, value: &Self::Value) -> Result<Vec<u16>, Self::Error> {
        Ok(self.value_to_string(value)?.encode_utf16().collect())
    }

    /// Apply JavaScript ToNumber without a text round trip.
    fn value_to_number(&mut self, value: &Self::Value) -> Result<f64, Self::Error>;

    /// Copy a genuine Float32Array view, honoring its offset and length.
    fn copy_float32_array(&mut self, value: &Self::Value) -> Result<Vec<f32>, Self::Error>;

    /// Copy a genuine Uint8Array view, honoring its offset and length.
    fn copy_uint8_array(&mut self, value: &Self::Value) -> Result<Vec<u8>, Self::Error>;

    /// Copy a genuine Float64Array view, honoring its offset and length.
    fn copy_float64_array(&mut self, _value: &Self::Value) -> Result<Vec<f64>, Self::Error> {
        Err(self.error("Float64Array is unavailable in this engine"))
    }

    /// Copy a Uint8Array or Uint8ClampedArray view, honoring its offset and
    /// length.
    fn copy_byte_array(&mut self, value: &Self::Value) -> Result<Vec<u8>, Self::Error> {
        self.copy_uint8_array(value)
    }

    /// Overwrite the start of a Uint8Array or Uint8ClampedArray view with
    /// `bytes`; an error when the view is shorter or detached.
    fn write_byte_array(&mut self, _target: &Self::Value, _bytes: &[u8]) -> Result<(), Self::Error> {
        Err(self.error("writing typed arrays is unavailable in this engine"))
    }

    /// Recover reflector native data (the JS → host bridge), or `None` if `value`
    /// is not a reflector.
    fn reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData>;

    /// Native data for a reflector **minted in the callback's current realm**,
    /// resolved in one step: the locality test and the decode cannot be
    /// separated, so a caller cannot decode first and check afterwards.
    ///
    /// The realm and arena it answers for are the *current callback's*: the
    /// realm [`current_realm`](Self::current_realm) reports, and therefore the
    /// DOM arena belonging to that realm's host. `None` for a value that is not
    /// a genuine reflector, for one minted in another realm (whose data indexes
    /// another arena), and for one whose native provenance is gone. Locality is
    /// read from immutable native provenance, not from a raw id or a public
    /// prototype, so neither is forgeable from script.
    ///
    /// [`reflector_data`](Self::reflector_data) stays agent-wide and is the
    /// deliberate cross-arena read: it says *which node*, never *which arena may
    /// dereference it*. A caller that wants an arena-local id wants this method.
    ///
    /// Single-realm backends have one realm and one arena, so the default
    /// answers exactly `reflector_data`.
    fn local_reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData> {
        self.reflector_data(value)
    }

    /// Mint a reflector carrying `data`, the in-callback mirror of
    /// [`ScriptEngineLive::make_reflector`]. A native callback that *returns* a host
    /// object (e.g. `document.createElement` handing JS a new `Node`) needs this:
    /// `reflector_data` recovers an incoming node, this mints an outgoing one. Both
    /// backends can build a reflector mid-call from the context they already hold
    /// (Nova's `Agent`, Boa's `Context`), so it sits on the base context rather than
    /// gating DOM callbacks behind a separate live-context trait.
    fn make_reflector(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error>;

    /// The **canonical** reflector for `data`: minted on first call and cached, so
    /// repeated calls for the same node return a reflector backed by the *same* JS
    /// object (`document.body === document.body`). Unlike [`make_reflector`], which
    /// mints a fresh object every time.
    ///
    /// The cache is necessarily **engine-side** (a cached reflector is an
    /// engine-native value — a Nova `Global`, a Boa `JsValue` — so it cannot live in
    /// neutral [`HostData`] without re-coupling the host layer to an engine). It
    /// lives in the same host-defined slot the engine already owns.
    fn reflector_for(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error>;

    /// Fetch the canonical reflector in its registered cache realm without
    /// changing the active callback realm. Storage ownership and object creation
    /// realm may differ from cache custody after an explicit relocation.
    fn reflector_for_in_realm(
        &mut self,
        realm: RealmId,
        data: ReflectorData,
    ) -> Result<Self::Value, RealmError> {
        if realm != self.current_realm() {
            return Err(RealmError::Unsupported);
        }
        self.reflector_for(data)
            .map_err(|_| RealmError::Refused("reflector creation failed"))
    }

    /// Move selected canonical cache entries and their existing roots to another
    /// registered realm. This changes cache custody, never the object's creation
    /// realm, native brand or prototype. Missing source entries are harmless;
    /// any destination collision must refuse the whole batch before mutation.
    /// No JS executes and no new reflector is minted during the move.
    fn relocate_reflectors(
        &mut self,
        _source: RealmId,
        _destination: RealmId,
        _data: &[ReflectorData],
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    /// Root the creation realm's canonical object, even from another callback realm.
    /// Roots are idempotent holds, not reference counts, matching `root_reflector`.
    fn root_reflector_in_realm(
        &mut self,
        realm: RealmId,
        data: ReflectorData,
    ) -> Result<(), RealmError> {
        if realm != self.current_realm() {
            return Err(RealmError::Unsupported);
        }
        if self.root_reflector(data) {
            Ok(())
        } else {
            Err(RealmError::Refused("reflector rooting unsupported"))
        }
    }

    /// Release a creation-realm root. An absent root is an idempotent success.
    fn unroot_reflector_in_realm(
        &mut self,
        realm: RealmId,
        data: ReflectorData,
    ) -> Result<(), RealmError> {
        if realm != self.current_realm() {
            return Err(RealmError::Unsupported);
        }
        self.unroot_reflector(data);
        Ok(())
    }

    /// Hold a **strong** engine root on the canonical reflector for `data`, the
    /// in-callback mirror of [`ScriptEngine::root_reflectors`]. Returns whether the
    /// root was taken. Used on the mint path (`dom::reflect_pinned`): a node that
    /// is connected to its document is rooted the moment script is handed it, so
    /// its wrapper identity is stable from the first handoff rather than from the
    /// next GC tick — the window an engine with an allocation-threshold collector
    /// (Boa) would otherwise collect in.
    fn root_reflector(&mut self, _data: ReflectorData) -> bool {
        false
    }

    /// Release the root taken by [`root_reflector`](Self::root_reflector).
    /// Idempotent.
    fn unroot_reflector(&mut self, _data: ReflectorData) {}

    /// Mint a JS string value. The read-surface mirror of [`value_to_string`]: a
    /// callback returning text (`getAttribute`, `tagName`, the `textContent` getter)
    /// builds it with this.
    ///
    /// [`value_to_string`]: CallCx::value_to_string
    fn make_string(&mut self, s: &str) -> Result<Self::Value, Self::Error>;

    /// Return a DOMString to script. JavaScript engines preserve every unit;
    /// the scalar-only language adapter receives U+FFFD for an unpaired unit.
    fn make_dom_string(&mut self, units: &[u16]) -> Result<Self::Value, Self::Error> {
        self.make_string(&String::from_utf16_lossy(units))
    }

    /// The `null` value, distinct from [`undefined`]. A miss returns `null`
    /// (`getElementById`, `getAttribute` on an absent attribute), per the DOM.
    ///
    /// [`undefined`]: CallCx::undefined
    fn make_null(&mut self) -> Self::Value;

    /// The `undefined` value (the usual callback return).
    fn undefined(&mut self) -> Self::Value;

    /// Attach Promise reactions using the engine's internal reaction operation,
    /// without creating the result Promise produced by `Promise.prototype.then`.
    /// This is the in-call counterpart of the specification's
    /// `PerformPromiseThen` with no result capability: it must not consult
    /// `promise.constructor` or `constructor[Symbol.species]`. `promise` must be
    /// a genuine Promise. Missing or non-callable handlers are treated as empty
    /// handlers, as they are by the Promise abstract operation.
    ///
    /// Backends that do not expose a native no-capability reaction primitive
    /// retain the default unsupported result; JS-facing stream installation
    /// should only rely on this operation where the backend overrides it.
    fn perform_promise_then(
        &mut self,
        _promise: &Self::Value,
        _on_fulfilled: &Self::Value,
        _on_rejected: &Self::Value,
    ) -> Result<(), Self::Error> {
        Err(self.error("Promise reaction attachment is unsupported by this engine"))
    }

    /// Mint a pending ("deferred") promise mid-call. Returns the JS promise value
    /// (the native callback returns it so JS can `await`) and a [`PromiseToken`] the
    /// host stashes (in host data) to settle the promise once the backing Rust future
    /// completes, via [`ScriptEngine::settle_host_promise`]. The in-callback mirror of
    /// [`ScriptEngine::new_host_promise`], and the primitive an async host call
    /// (`fetch`, `callModel`) is built from: return a promise now, resolve it later.
    fn new_host_promise(&mut self) -> Result<(Self::Value, PromiseToken), Self::Error>;

    /// The realm this callback is running in.
    ///
    /// A native sink needs it for exactly one reason: a platform object's
    /// wrapper is per-realm (WebIDL), and the wrapper a cross-realm read must
    /// return is the one in the object's **own** realm, not the caller's. A
    /// backend without realms answers [`MAIN_REALM`], which is true there.
    /// Actual JavaScript receiver of this native invocation.
    fn this_value(&mut self) -> Self::Value {
        self.undefined()
    }

    /// Creation realm of a directly identifiable function object, without
    /// executing script or reading its prototype. None for unsupported
    /// callables and non-function callback objects.
    fn function_realm(&mut self, _value: &Self::Value) -> Option<RealmId> {
        None
    }

    /// Realm of the nearest authored caller at native entry. Backends supporting
    /// realms skip native call/apply trampolines and preserve authored callbacks.
    /// Hosts needing HTML's backup incumbent settings stack must track it separately.
    fn caller_realm(&mut self) -> RealmId {
        self.current_realm()
    }

    fn current_realm(&mut self) -> RealmId {
        MAIN_REALM
    }
}

/// Live-DOM extension: native-data reflectors (plan Part 3 / Appendix A Finding 2).
/// The reflector is the bridge object — a JS-visible value carrying a host
/// [`ReflectorData`] the host can recover later.
pub trait ScriptEngineLive: ScriptEngine {
    /// Create a JS value carrying `data` as JS-opaque native data. The host hands
    /// this to JS (as a global, a property, a callback argument, …).
    fn make_reflector(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error>;

    /// Recover the native data from a reflector value (the JS → host bridge).
    /// `None` if `value` is not a reflector created by [`make_reflector`].
    fn reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData>;
}
