use std::any::Any;
use std::rc::Rc;

mod modules;
mod value;

pub use modules::{
    ExportTarget, ImportAnswer, ImportCall, ImportHandler, ImportPhase, ImportRequest, ImportToken,
    ModuleError, ModuleId, ScriptOrigin, ScriptSource,
};
pub use value::{HostFunction, ScriptValue, ValueEngine, ValueError};

pub type ReflectorData = u64;

pub type PromiseToken = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    Unbounded,
    Steps(u64),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExecutionCapabilities {
    pub bounded_eval_vm: bool,
    pub bounded_pump_jobs: bool,
    pub bounded_pump_vm: bool,
    pub pump_from_call: bool,
}

#[derive(Debug)]
pub enum BoundedEvalError<E> {
    Unsupported,
    Engine(E),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmInstallError {
    Unsupported,
    Engine(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PumpOutcome {
    Quiescent,
    Pending,
    UnsupportedBound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionPhase {
    Parse,
    Load,
    Resolution,
    Runtime,
}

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

pub struct ObservedExecution<V> {
    pub observation: ExecutionObservation,
    pub thrown: Option<V>,
}

impl<V> From<ExecutionObservation> for ObservedExecution<V> {
    fn from(observation: ExecutionObservation) -> Self {
        Self { observation, thrown: None }
    }
}

pub enum ModuleObservation<V> {
    Final(ObservedExecution<V>),
    Pending(V),
}

pub type RealmId = u32;

pub const MAIN_REALM: RealmId = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealmError {
    Unsupported,
    Refused(&'static str),
    NoSuchRealm(RealmId),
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

pub type HostData = Rc<dyn Any>;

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

pub const WINDOW_PROXY_ACCESS_SLOT: &str = "__windowProxyAccess";

pub const WINDOW_PROXY_HANDLER_SLOT: &str = "__windowProxyHandler";

pub const WINDOW_PROXY_TARGET_SLOT: &str = "__windowProxyTarget";

pub trait ScriptEngine: Sized {
    const NATIVE_FUNCTIONS_USE_BUILTIN_DESCRIPTOR: bool = false;

    fn native_worker_backend() -> Option<&'static str> {
        None
    }
    fn execution_capabilities() -> ExecutionCapabilities {
        ExecutionCapabilities::default()
    }
    type Value: 'static;
    type Error: core::fmt::Debug;

    type CallCx<'a>: CallCx<Value = Self::Value, Error = Self::Error>
    where
        Self: 'a;

    fn new() -> Result<Self, Self::Error>;

    fn eval(&mut self, source: &str) -> Result<Self::Value, Self::Error>;

    fn observe_script(&mut self, _realm: RealmId, _source: &str) -> ObservedExecution<Self::Value> {
        ExecutionObservation::Unsupported.into()
    }

    fn call_function(
        &mut self,
        _function: &Self::Value,
        _this: &Self::Value,
        _args: &[Self::Value],
    ) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn host_string(&mut self, _value: &str) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn eval_module(
        &mut self,
        _source: &str,
        _base_url: &str,
        _resolve: &mut dyn FnMut(&str, &str) -> Option<(String, String)>,
    ) -> Result<Option<Self::Value>, Self::Error> {
        Ok(None)
    }

    fn observe_module(
        &mut self,
        _realm: RealmId,
        _source: &str,
        _base_url: &str,
        _resolve: &mut dyn FnMut(&str, &str) -> Option<(String, String)>,
    ) -> ModuleObservation<Self::Value> {
        ModuleObservation::Final(ExecutionObservation::Unsupported.into())
    }

    fn poll_module(&mut self, _pending: &Self::Value) -> ObservedExecution<Self::Value> {
        ExecutionObservation::Unsupported.into()
    }

    fn set_owned_module_resolver(
        &mut self,
        _resolve: Option<Box<dyn FnMut(&str, &str) -> Option<(String, String)>>>,
    ) -> bool {
        false
    }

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

    fn install_webassembly(&mut self, realm: RealmId) -> Result<(), WasmInstallError> {
        let _ = realm;
        Err(WasmInstallError::Unsupported)
    }

    fn install_webassembly_from_call(_cx: &mut Self::CallCx<'_>) -> Result<(), WasmInstallError> {
        Err(WasmInstallError::Unsupported)
    }

    fn set_webassembly_fuel(&mut self, fuel: Option<u64>) -> Result<(), WasmInstallError> {
        let _ = fuel;
        Err(WasmInstallError::Unsupported)
    }

    fn value_to_string(&mut self, value: &Self::Value) -> Result<String, Self::Error>;

    fn describe_error(&mut self, error: &Self::Error) -> String {
        format!("{error:?}")
    }

    fn set_global(&mut self, name: &str, value: &Self::Value) -> Result<(), Self::Error>;

    fn set_host_data(&mut self, data: HostData);

    fn set_date_source(&mut self, _source: std::rc::Rc<dyn Fn() -> f64>) {}

    fn set_function<F: NativeFn<Self>>(
        &mut self,
        name: &str,
        length: usize,
    ) -> Result<(), Self::Error>;

    fn pump(&mut self, budget: Budget) -> PumpOutcome;

    fn take_pump_error(&mut self) -> Option<String> {
        None
    }

    fn pump_microtasks(&mut self) {
        let _ = self.pump(Budget::Unbounded);
    }

    fn new_host_promise(&mut self) -> Result<(Self::Value, PromiseToken), Self::Error>;

    fn settle_host_promise(
        &mut self,
        token: PromiseToken,
        outcome: Result<&Self::Value, &Self::Value>,
    ) -> Result<(), Self::Error>;

    fn drain_dead_reflectors(&mut self) -> Vec<ReflectorData> {
        Vec::new()
    }

    fn force_gc(&mut self) {}

    fn minted_reflectors(&mut self) -> Vec<ReflectorData> {
        Vec::new()
    }

    fn root_reflectors(&mut self, _data: &[ReflectorData]) {}

    fn unroot_reflectors(&mut self, _data: &[ReflectorData]) {}

    fn rooted_reflector_count(&mut self) -> usize {
        0
    }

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

    fn rooted_reflector_count_in_realm(&mut self, realm: RealmId) -> Result<usize, RealmError> {
        if realm == MAIN_REALM {
            Ok(self.rooted_reflector_count())
        } else {
            Err(RealmError::Unsupported)
        }
    }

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

    fn create_realm_from_call(
        _cx: &mut Self::CallCx<'_>,
        _data: HostData,
        _initialize: impl for<'a> FnOnce(&mut Self::CallCx<'a>) -> Result<(), RealmError>,
    ) -> Result<RealmId, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn eval_from_call(
        _cx: &mut Self::CallCx<'_>,
        _source: &str,
    ) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn set_function_from_call<F: NativeFn<Self>>(
        _cx: &mut Self::CallCx<'_>,
        _name: &str,
        _length: usize,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn eval_in_realm_from_call(
        _cx: &mut Self::CallCx<'_>,
        _realm: RealmId,
        _source: &str,
    ) -> Result<Self::Value, Self::Error> {
        Err(_cx.error("realm operation is unsupported"))
    }

    fn call_from_call(
        _cx: &mut Self::CallCx<'_>,
        _function: &Self::Value,
        _this: &Self::Value,
        _args: &[Self::Value],
    ) -> Result<Self::Value, Self::Error> {
        Err(_cx.error("realm operation is unsupported"))
    }

    fn pump_microtasks_from_call(_cx: &mut Self::CallCx<'_>) -> Result<Option<String>, RealmError> {
        Err(RealmError::Refused("this backend cannot drain its job queue from a native call"))
    }

    fn realm_global_from_call(
        _cx: &mut Self::CallCx<'_>,
        _realm: RealmId,
    ) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn discard_realm_from_call(
        _cx: &mut Self::CallCx<'_>,
        _realm: RealmId,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn set_global_from_call(
        _cx: &mut Self::CallCx<'_>,
        _name: &str,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn finish_global_this_from_call(
        _cx: &mut Self::CallCx<'_>,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn set_import_handler(&mut self, _handler: Option<ImportHandler<Self::Value>>) -> bool {
        false
    }

    fn create_module_from_call(
        _cx: &mut Self::CallCx<'_>,
        _source: ScriptSource<'_>,
    ) -> Result<ModuleId, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn set_import_meta_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
        _properties: Vec<(String, Self::Value)>,
    ) -> Result<(), ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn module_requests_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
    ) -> Result<Vec<ImportRequest>, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn answer_module_request_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
        _request: usize,
        _answer: ModuleId,
    ) -> Result<(), ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn link_module_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
    ) -> Result<(), ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn evaluate_module_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
    ) -> Result<Self::Value, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn module_namespace_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
    ) -> Result<Self::Value, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn module_export_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
        _name: &str,
    ) -> Result<ExportTarget, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn clear_module_binding_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
        _binding: &str,
    ) -> Result<(), ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn set_module_source_from_call(
        _cx: &mut Self::CallCx<'_>,
        _module: ModuleId,
        _source: &Self::Value,
    ) -> Result<(), ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn abstract_module_source_from_call(
        _cx: &mut Self::CallCx<'_>,
    ) -> Result<Self::Value, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn release_module_from_call(_cx: &mut Self::CallCx<'_>, _module: ModuleId) {}

    fn finish_import_from_call(
        _cx: &mut Self::CallCx<'_>,
        _token: ImportToken,
        _result: Result<ModuleId, &Self::Value>,
    ) -> Result<(), ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn run_script_from_call(
        _cx: &mut Self::CallCx<'_>,
        _source: ScriptSource<'_>,
    ) -> Result<Self::Value, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn make_error_from_call(
        _cx: &mut Self::CallCx<'_>,
        _kind: NativeErrorKind,
        _message: &str,
    ) -> Result<Self::Value, ModuleError<Self::Value>> {
        Err(ModuleError::Unsupported)
    }

    fn supports_realms(&self) -> bool {
        false
    }

    fn create_realm(&mut self) -> Result<RealmId, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn discard_realm(&mut self, _realm: RealmId) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn eval_in_realm(&mut self, _realm: RealmId, _source: &str) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn realm_global(&mut self, _realm: RealmId) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn new_window_proxy_from_call(_cx: &mut Self::CallCx<'_>) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn new_window_proxy_in_realm(&mut self, _realm: RealmId) -> Result<Self::Value, RealmError> {
        Err(RealmError::Unsupported)
    }

    fn finish_global_this_in_realm(
        &mut self,
        _realm: RealmId,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn set_global_in_realm(
        &mut self,
        _realm: RealmId,
        _name: &str,
        _value: &Self::Value,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn set_function_in_realm<F: NativeFn<Self>>(
        &mut self,
        _realm: RealmId,
        _name: &str,
        _length: usize,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

    fn set_host_data_in_realm(
        &mut self,
        _realm: RealmId,
        _data: HostData,
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }
}

pub trait ScriptEngineSnapshot: ScriptEngine {
    fn snapshot_clone(&mut self) -> Result<Self, Self::Error>;
}

pub trait NativeFn<E: ScriptEngine> {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error>;
}

pub trait CallCx {
    type Value;
    type Error;

    fn error(&mut self, message: &str) -> Self::Error;

    fn arg(&mut self, i: usize) -> Self::Value;

    fn make_html_dda_proxy(
        &mut self,
        _target: &Self::Value,
        _handler: &Self::Value,
    ) -> Result<Self::Value, Self::Error> {
        Ok(self.undefined())
    }

    fn make_node_list_length_getter(
        &mut self,
        _backing: &Self::Value,
        _live_length: &Self::Value,
    ) -> Result<Self::Value, Self::Error> {
        Ok(self.undefined())
    }

    fn host_data(&self) -> Option<HostData>;

    fn value_to_string(&mut self, value: &Self::Value) -> Result<String, Self::Error>;

    fn value_to_dom_string(&mut self, value: &Self::Value) -> Result<Vec<u16>, Self::Error> {
        Ok(self.value_to_string(value)?.encode_utf16().collect())
    }

    fn value_to_number(&mut self, value: &Self::Value) -> Result<f64, Self::Error>;

    fn copy_float32_array(&mut self, value: &Self::Value) -> Result<Vec<f32>, Self::Error>;

    fn copy_uint8_array(&mut self, value: &Self::Value) -> Result<Vec<u8>, Self::Error>;

    fn copy_float64_array(&mut self, _value: &Self::Value) -> Result<Vec<f64>, Self::Error> {
        Err(self.error("Float64Array is unavailable in this engine"))
    }

    fn copy_byte_array(&mut self, value: &Self::Value) -> Result<Vec<u8>, Self::Error> {
        self.copy_uint8_array(value)
    }

    fn write_byte_array(&mut self, _target: &Self::Value, _bytes: &[u8]) -> Result<(), Self::Error> {
        Err(self.error("writing typed arrays is unavailable in this engine"))
    }

    fn reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData>;

    fn local_reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData> {
        self.reflector_data(value)
    }

    fn make_reflector(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error>;

    fn reflector_for(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error>;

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

    fn relocate_reflectors(
        &mut self,
        _source: RealmId,
        _destination: RealmId,
        _data: &[ReflectorData],
    ) -> Result<(), RealmError> {
        Err(RealmError::Unsupported)
    }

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

    fn root_reflector(&mut self, _data: ReflectorData) -> bool {
        false
    }

    fn unroot_reflector(&mut self, _data: ReflectorData) {}

    fn make_string(&mut self, s: &str) -> Result<Self::Value, Self::Error>;

    fn make_dom_string(&mut self, units: &[u16]) -> Result<Self::Value, Self::Error> {
        self.make_string(&String::from_utf16_lossy(units))
    }

    fn make_null(&mut self) -> Self::Value;

    fn undefined(&mut self) -> Self::Value;

    fn perform_promise_then(
        &mut self,
        _promise: &Self::Value,
        _on_fulfilled: &Self::Value,
        _on_rejected: &Self::Value,
    ) -> Result<(), Self::Error> {
        Err(self.error("Promise reaction attachment is unsupported by this engine"))
    }

    fn new_host_promise(&mut self) -> Result<(Self::Value, PromiseToken), Self::Error>;

    fn this_value(&mut self) -> Self::Value {
        self.undefined()
    }

    fn function_realm(&mut self, _value: &Self::Value) -> Option<RealmId> {
        None
    }

    fn caller_realm(&mut self) -> RealmId {
        self.current_realm()
    }

    fn current_realm(&mut self) -> RealmId {
        MAIN_REALM
    }
}

pub trait ScriptEngineLive: ScriptEngine {
    fn make_reflector(&mut self, data: ReflectorData) -> Result<Self::Value, Self::Error>;

    fn reflector_data(&mut self, value: &Self::Value) -> Option<ReflectorData>;
}
