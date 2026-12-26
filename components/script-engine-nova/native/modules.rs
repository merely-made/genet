use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nova_vm::ecmascript::{
    AbstractModule, Agent, BindingName, ExceptionType, GraphLoadingStateRecord, HostDefined,
    ImportPhase as SourcePhase, JsError, JsResult, ModuleRequest, Object, Promise, PropertyKey,
    Referrer, ResolvedBinding, SourceTextModule, String as JsString, Value,
    finish_loading_imported_module, parse_module, parse_script, script_evaluation,
};
use nova_vm::engine::{Bindable, Global, NoGcScope};
use script_engine_api::{
    CallCx, ExportTarget, ImportAnswer, ImportCall, ImportHandler, ImportPhase, ImportRequest,
    ImportToken, ModuleError, ModuleId, NativeErrorKind, RealmId, ScriptOrigin, ScriptSource,
};

use super::{NovaCallCx, NovaHostSlot, NovaValue, RealmRegistry};

type Failure = ModuleError<NovaValue>;

struct ScriptRecord {
    origin: ScriptOrigin,
}

pub(super) struct ModuleRecord {
    id: ModuleId,
    origin: Option<ScriptOrigin>,
    answers: RefCell<HashMap<usize, ModuleId>>,
    meta: RefCell<Vec<(String, NovaValue)>>,
}

struct OpenImport {
    realm: RealmId,
    referrer: Global<Referrer<'static>>,
    request: Global<ModuleRequest<'static>>,
    promise: Global<Promise<'static>>,
}

#[derive(Default)]
pub(super) struct ModuleTable {
    next_module: Cell<ModuleId>,
    next_import: Cell<ImportToken>,
    modules: RefCell<HashMap<ModuleId, (RealmId, Global<AbstractModule<'static>>)>>,
    imports: RefCell<HashMap<ImportToken, OpenImport>>,
}

fn next(counter: &Cell<u64>) -> u64 {
    let value = counter.get() + 1;
    counter.set(value);
    value
}

impl ModuleTable {
    fn module<'gc>(
        &self,
        agent: &Agent,
        id: ModuleId,
        gc: NoGcScope<'gc, '_>,
    ) -> Option<AbstractModule<'gc>> {
        self.modules
            .borrow()
            .get(&id)
            .map(|(_, module)| module.get(agent, gc))
    }

    pub(super) fn is_used(&self) -> bool {
        !self.modules.borrow().is_empty() || !self.imports.borrow().is_empty()
    }

    pub(super) fn release_realm(&self, agent: &Agent, realm: RealmId) {
        let released: Vec<_> = self
            .modules
            .borrow_mut()
            .extract_if(|_, (owner, _)| *owner == realm)
            .collect();
        for (_, (_, module)) in released {
            module.take(agent);
        }
        let dropped: Vec<_> = self
            .imports
            .borrow_mut()
            .extract_if(|_, import| import.realm == realm)
            .collect();
        for (_, import) in dropped {
            import.referrer.take(agent);
            import.request.take(agent);
            import.promise.take(agent);
        }
    }
}

fn registry(cx: &NovaCallCx<'_>) -> Result<Rc<RealmRegistry>, Failure> {
    cx.agent
        .current_realm(cx.gc.nogc())
        .host_defined(cx.agent)
        .and_then(|data| {
            data.downcast_ref::<NovaHostSlot>()
                .map(|slot| slot.registry.clone())
        })
        .ok_or_else(|| ModuleError::Engine("realm carries no host slot".into()))
}

fn module(
    cx: &NovaCallCx<'_>,
    registry: &RealmRegistry,
    id: ModuleId,
) -> Result<AbstractModule<'static>, Failure> {
    registry
        .modules
        .module(cx.agent, id, cx.gc.nogc())
        .map(Bindable::unbind)
        .ok_or(ModuleError::NoSuchModule(id))
}

fn value(cx: &NovaCallCx<'_>, value: Value) -> NovaValue {
    NovaValue::new(Global::new(cx.agent, value.unbind()), &cx.release)
}

fn thrown(cx: &NovaCallCx<'_>, error: JsError) -> Failure {
    ModuleError::Thrown(value(cx, error.value()))
}

fn record(agent: &Agent, module: AbstractModule) -> Option<Rc<ModuleRecord>> {
    module
        .host_defined(agent)
        .and_then(|data| data.downcast::<ModuleRecord>().ok())
}

fn describe(agent: &Agent, request: ModuleRequest) -> ImportRequest {
    let text = |string: JsString| string.to_string_lossy(agent).into_owned();
    ImportRequest {
        specifier: text(request.specifier(agent)),
        attributes: request
            .attributes(agent)
            .iter()
            .map(|attribute| (text(attribute.key()), text(attribute.value())))
            .collect(),
        phase: match request.phase(agent) {
            SourcePhase::Source => ImportPhase::Source,
            SourcePhase::Evaluation => ImportPhase::Evaluation,
        },
    }
}

fn exception_type(kind: NativeErrorKind) -> ExceptionType {
    match kind {
        NativeErrorKind::Error => ExceptionType::Error,
        NativeErrorKind::AggregateError => ExceptionType::AggregateError,
        NativeErrorKind::EvalError => ExceptionType::EvalError,
        NativeErrorKind::RangeError => ExceptionType::RangeError,
        NativeErrorKind::ReferenceError => ExceptionType::ReferenceError,
        NativeErrorKind::SyntaxError => ExceptionType::SyntaxError,
        NativeErrorKind::TypeError => ExceptionType::TypeError,
        NativeErrorKind::URIError => ExceptionType::UriError,
    }
}

fn load_error<'gc>(agent: &mut Agent, message: &str, gc: NoGcScope<'gc, '_>) -> JsError<'gc> {
    agent.throw_exception(ExceptionType::Error, message.to_owned(), gc)
}

pub(super) fn refuse_request<'gc>(
    agent: &mut Agent,
    referrer: Referrer<'gc>,
    request: ModuleRequest<'gc>,
    payload: &mut GraphLoadingStateRecord<'gc>,
    gc: NoGcScope<'gc, '_>,
) {
    let specifier = request.specifier(agent);
    let message = format!(
        "Failed to load \"{}\": this host loads no modules",
        specifier.to_string_lossy(agent)
    );
    let error = agent.throw_exception(ExceptionType::TypeError, message, gc);
    finish_loading_imported_module(agent, referrer, request, payload, Err(error), gc);
}

pub(super) fn answer_request<'gc>(
    agent: &mut Agent,
    record: &ModuleRecord,
    referrer: Referrer<'gc>,
    request: ModuleRequest<'gc>,
    payload: &mut GraphLoadingStateRecord<'gc>,
    gc: NoGcScope<'gc, '_>,
) {
    let answer = (|| {
        let realm = referrer.realm(agent, gc).host_defined(agent)?;
        let table = &realm.downcast_ref::<NovaHostSlot>()?.registry.modules;
        let index = table
            .module(agent, record.id, gc)?
            .requested_modules(agent)
            .iter()
            .position(|known| *known == request)?;
        let id = *record.answers.borrow().get(&index)?;
        table.module(agent, id, gc)
    })();
    let result = match answer {
        Some(module) => Ok(module),
        None => Err(load_error(agent, "module request has no answer", gc)),
    };
    finish_loading_imported_module(agent, referrer, request, payload, result, gc);
}

pub(super) fn answer_import<'gc>(
    agent: &mut Agent,
    handler: &ImportHandler<NovaValue>,
    promise: Promise<'gc>,
    referrer: Referrer<'gc>,
    request: ModuleRequest<'gc>,
    payload: &mut GraphLoadingStateRecord<'gc>,
    gc: NoGcScope<'gc, '_>,
) {
    let realm = referrer.realm(agent, gc).host_defined(agent);
    let result = match realm
        .as_ref()
        .and_then(|data| data.downcast_ref::<NovaHostSlot>())
    {
        None => Err(load_error(agent, "realm carries no host slot", gc)),
        Some(slot) => {
            let table = &slot.registry.modules;
            let token = next(&table.next_import);
            let origin = referrer.host_defined(agent).and_then(|data| {
                data.downcast_ref::<ScriptRecord>()
                    .map(|script| script.origin)
                    .or_else(|| {
                        data.downcast_ref::<ModuleRecord>()
                            .and_then(|module| module.origin)
                    })
            });
            let call = ImportCall {
                token,
                realm: slot.id,
                origin,
                request: describe(agent, request),
            };
            match handler(call) {
                ImportAnswer::Later => {
                    table.imports.borrow_mut().insert(
                        token,
                        OpenImport {
                            realm: slot.id,
                            referrer: Global::new(agent, referrer.unbind()),
                            request: Global::new(agent, request.unbind()),
                            promise: Global::new(agent, promise.unbind()),
                        },
                    );
                    return;
                },
                ImportAnswer::Module(id) => match table.module(agent, id, gc) {
                    Some(module) => Ok(module),
                    None => Err(load_error(agent, "no such module", gc)),
                },
                ImportAnswer::Throw(value) => Err(JsError::new(value.get(agent, gc).bind(gc))),
                ImportAnswer::Fail(kind, message) => {
                    Err(agent.throw_exception(exception_type(kind), message, gc))
                },
            }
        },
    };
    finish_loading_imported_module(agent, referrer, request, payload, result, gc);
}

pub(super) fn meta_properties<'gc>(
    agent: &mut Agent,
    module: SourceTextModule,
    gc: NoGcScope<'gc, '_>,
) -> Vec<(PropertyKey<'gc>, Value<'gc>)> {
    let Some(record) = record(agent, module.into()) else {
        return Vec::new();
    };
    let properties = std::mem::take(&mut *record.meta.borrow_mut());
    properties
        .into_iter()
        .map(|(name, value)| {
            let key = PropertyKey::from_str(agent, &name, gc);
            (key, value.get(agent, gc).bind(gc))
        })
        .collect()
}

pub(super) fn create(
    cx: &mut NovaCallCx<'_>,
    source: ScriptSource<'_>,
) -> Result<ModuleId, Failure> {
    let registry = registry(cx)?;
    let owner = cx.current_realm();
    let gc = cx.gc.nogc();
    let id = next(&registry.modules.next_module);
    let record = Rc::new(ModuleRecord {
        id,
        origin: source.origin,
        answers: RefCell::default(),
        meta: RefCell::default(),
    });
    let realm = cx.agent.current_realm(gc);
    let text = JsString::from_str(cx.agent, source.text, gc);
    match parse_module(cx.agent, text, realm, Some(record as HostDefined), gc) {
        Ok(module) => {
            let module = Global::new(cx.agent, AbstractModule::from(module).unbind());
            registry
                .modules
                .modules
                .borrow_mut()
                .insert(id, (owner, module));
            Ok(id)
        },
        Err(errors) => {
            let message = errors.first().map(|error| error.message.to_string());
            Err(syntax_error(cx, message))
        },
    }
}

fn syntax_error(cx: &mut NovaCallCx<'_>, message: Option<String>) -> Failure {
    let message = message.unwrap_or_else(|| "parse error".to_owned());
    match make_error(cx, NativeErrorKind::SyntaxError, &message) {
        Ok(error) => ModuleError::Thrown(error),
        Err(failure) => failure,
    }
}

pub(super) fn set_meta(
    cx: &mut NovaCallCx<'_>,
    id: ModuleId,
    properties: Vec<(String, NovaValue)>,
) -> Result<(), Failure> {
    let registry = registry(cx)?;
    let module = module(cx, &registry, id)?;
    let record = record(cx.agent, module).ok_or(ModuleError::NoSuchModule(id))?;
    *record.meta.borrow_mut() = properties;
    Ok(())
}

pub(super) fn requests(
    cx: &mut NovaCallCx<'_>,
    id: ModuleId,
) -> Result<Vec<ImportRequest>, Failure> {
    let registry = registry(cx)?;
    let module = module(cx, &registry, id)?;
    let agent: &Agent = cx.agent;
    Ok(module
        .requested_modules(agent)
        .iter()
        .map(|request| describe(agent, *request))
        .collect())
}

pub(super) fn answer(
    cx: &mut NovaCallCx<'_>,
    id: ModuleId,
    request: usize,
    answer: ModuleId,
) -> Result<(), Failure> {
    let registry = registry(cx)?;
    module(cx, &registry, answer)?;
    let module = module(cx, &registry, id)?;
    if request >= module.requested_modules(cx.agent).len() {
        return Err(ModuleError::NoSuchRequest(request));
    }
    let record = record(cx.agent, module).ok_or(ModuleError::NoSuchModule(id))?;
    record.answers.borrow_mut().insert(request, answer);
    Ok(())
}

fn load(cx: &mut NovaCallCx<'_>, module: AbstractModule<'static>) -> Result<(), Failure> {
    let gc = cx.gc.nogc();
    let loaded = module.load_requested_modules(cx.agent, None, gc);
    match loaded.try_get_result(cx.agent, gc) {
        Some(Ok(_)) => Ok(()),
        _ => Err(ModuleError::Engine("a module request has no answer".into())),
    }
}

pub(super) fn link(cx: &mut NovaCallCx<'_>, id: ModuleId) -> Result<(), Failure> {
    linked(cx, id).map(|_| ())
}

fn linked(cx: &mut NovaCallCx<'_>, id: ModuleId) -> Result<AbstractModule<'static>, Failure> {
    let registry = registry(cx)?;
    let module = module(cx, &registry, id)?;
    load(cx, module)?;
    let result = module.link(cx.agent, cx.gc.nogc()).unbind();
    result.map_err(|error| thrown(cx, error))?;
    Ok(module)
}

pub(super) fn evaluate(cx: &mut NovaCallCx<'_>, id: ModuleId) -> Result<NovaValue, Failure> {
    let module = linked(cx, id)?;
    let promise = module.evaluate(cx.agent, cx.gc.reborrow()).unbind();
    Ok(value(cx, promise.into()))
}

pub(super) fn namespace(cx: &mut NovaCallCx<'_>, id: ModuleId) -> Result<NovaValue, Failure> {
    let module = linked(cx, id)?;
    let namespace = module.module_namespace(cx.agent, cx.gc.nogc()).unbind();
    Ok(value(cx, namespace.into()))
}

pub(super) fn export(
    cx: &mut NovaCallCx<'_>,
    id: ModuleId,
    name: &str,
) -> Result<ExportTarget, Failure> {
    let registry = registry(cx)?;
    let module = module(cx, &registry, id)?;
    load(cx, module)?;
    let gc = cx.gc.nogc();
    let name = JsString::from_str(cx.agent, name, gc);
    let (target, binding) = match module.resolve_exported_name(cx.agent, name, gc) {
        None => return Ok(ExportTarget::Missing),
        Some(ResolvedBinding::Ambiguous) => return Ok(ExportTarget::Ambiguous),
        Some(ResolvedBinding::Resolved {
            module,
            binding_name,
        }) => (module, binding_name),
    };
    let target = record(cx.agent, target)
        .ok_or_else(|| ModuleError::Engine("module is not the host's".into()))?
        .id;
    Ok(match binding {
        BindingName::Name(name) => {
            ExportTarget::Binding(target, name.to_string_lossy(cx.agent).into_owned())
        },
        BindingName::Namespace => ExportTarget::Namespace(target),
        BindingName::Source => ExportTarget::Source(target),
    })
}

pub(super) fn clear_binding(
    cx: &mut NovaCallCx<'_>,
    id: ModuleId,
    binding: &str,
) -> Result<(), Failure> {
    let module = linked(cx, id)?;
    let gc = cx.gc.nogc();
    let binding = JsString::from_str(cx.agent, binding, gc);
    module.uninitialize_binding(cx.agent, binding, gc);
    Ok(())
}

pub(super) fn set_source(
    cx: &mut NovaCallCx<'_>,
    id: ModuleId,
    source: &NovaValue,
) -> Result<(), Failure> {
    let registry = registry(cx)?;
    let module = module(cx, &registry, id)?;
    let source = Object::try_from(source.get(cx.agent, cx.gc.nogc()))
        .map_err(|_| ModuleError::Engine("a module source must be an object".into()))?;
    module.set_module_source(cx.agent, source);
    Ok(())
}

pub(super) fn abstract_module_source(cx: &mut NovaCallCx<'_>) -> NovaValue {
    let constructor = cx
        .agent
        .current_realm(cx.gc.nogc())
        .abstract_module_source(cx.agent)
        .unbind();
    value(cx, constructor.into())
}

pub(super) fn release(cx: &mut NovaCallCx<'_>, id: ModuleId) {
    let Ok(registry) = registry(cx) else {
        return;
    };
    let released = registry.modules.modules.borrow_mut().remove(&id);
    if let Some((_, module)) = released {
        module.take(cx.agent);
    }
}

pub(super) fn finish_import(
    cx: &mut NovaCallCx<'_>,
    token: ImportToken,
    result: Result<ModuleId, &NovaValue>,
) -> Result<(), Failure> {
    let registry = registry(cx)?;
    let answer = result
        .map(|id| module(cx, &registry, id))
        .map_err(|error| error.get(cx.agent, cx.gc.nogc()));
    let answer: JsResult<'static, AbstractModule<'static>> = match answer {
        Ok(module) => Ok(module?),
        Err(error) => Err(JsError::new(error)),
    };
    let import = registry
        .modules
        .imports
        .borrow_mut()
        .remove(&token)
        .ok_or(ModuleError::NoSuchImport(token))?;
    let gc = cx.gc.nogc();
    let promise = import.promise.take(cx.agent).bind(gc);
    finish_loading_imported_module(
        cx.agent,
        import.referrer.take(cx.agent).bind(gc),
        import.request.take(cx.agent).bind(gc),
        &mut GraphLoadingStateRecord::for_import_call(promise),
        answer.bind(gc),
        gc,
    );
    Ok(())
}

pub(super) fn run_script(
    cx: &mut NovaCallCx<'_>,
    source: ScriptSource<'_>,
) -> Result<NovaValue, Failure> {
    let gc = cx.gc.nogc();
    let realm = cx.agent.current_realm(gc);
    let text = JsString::from_str(cx.agent, source.text, gc);
    let host_defined = source
        .origin
        .map(|origin| Rc::new(ScriptRecord { origin }) as HostDefined);
    let script = match parse_script(cx.agent, text, realm, false, host_defined, gc) {
        Ok(script) => script.unbind(),
        Err(errors) => {
            let message = errors.first().map(|error| error.message.to_string());
            return Err(syntax_error(cx, message).before_running());
        },
    };
    let result = script_evaluation(cx.agent, script, cx.gc.reborrow()).unbind();
    match result {
        Ok(result) => Ok(value(cx, result)),
        Err(error) => Err(thrown(cx, error)),
    }
}

pub(super) fn make_error(
    cx: &mut NovaCallCx<'_>,
    kind: NativeErrorKind,
    message: &str,
) -> Result<NovaValue, Failure> {
    let error = cx
        .agent
        .throw_exception(exception_type(kind), message.to_owned(), cx.gc.nogc())
        .value()
        .unbind();
    Ok(value(cx, error))
}
