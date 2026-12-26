use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::{Future, ready};
use std::path::Path;
use std::rc::Rc;

use boa_engine::builtins::promise::PromiseState;
use boa_engine::module::{
    BindingName, DynamicImport, ImportPhase as SourcePhase, ModuleLoader, ModuleRequest, Referrer,
    ResolveExportError,
};
use boa_engine::parser::source::ReadChar;
use boa_engine::realm::Realm;
use boa_engine::{
    Context, HostDefined, JsData, JsError, JsNativeError, JsObject, JsResult, JsString, JsValue,
    Module, Script, Source,
};
use boa_gc::{Finalize, GcRefCell, Trace};
use script_engine_api::{
    ExportTarget, ImportAnswer, ImportCall, ImportHandler, ImportPhase, ImportRequest, ImportToken,
    MAIN_REALM, ModuleError, ModuleId, NativeErrorKind, RealmId, ScriptOrigin, ScriptSource,
};

use super::{BoaCallCx, RealmSlot, realm_id_of};

type Failure = ModuleError<JsValue>;

#[derive(Trace, Finalize, JsData)]
struct OriginRecord {
    #[unsafe_ignore_trace]
    origin: ScriptOrigin,
}

#[derive(Trace, Finalize, JsData)]
struct ModuleRecord {
    #[unsafe_ignore_trace]
    id: ModuleId,
    meta: GcRefCell<Vec<(JsString, JsValue)>>,
}

#[derive(Default)]
pub(super) struct ModuleTable {
    next_module: Cell<ModuleId>,
    next_import: Cell<ImportToken>,
    modules: RefCell<HashMap<ModuleId, (RealmId, Module)>>,
    imports: RefCell<HashMap<ImportToken, (RealmId, DynamicImport)>>,
    handler: RefCell<Option<ImportHandler<JsValue>>>,
}

fn next(counter: &Cell<u64>) -> u64 {
    let value = counter.get() + 1;
    counter.set(value);
    value
}

impl ModuleTable {
    fn module(&self, id: ModuleId) -> Result<Module, Failure> {
        self.modules
            .borrow()
            .get(&id)
            .map(|(_, module)| module.clone())
            .ok_or(ModuleError::NoSuchModule(id))
    }

    pub(super) fn set_handler(&self, handler: Option<ImportHandler<JsValue>>) {
        *self.handler.borrow_mut() = handler;
    }

    pub(super) fn release_realm(&self, realm: RealmId) {
        self.modules
            .borrow_mut()
            .retain(|_, (owner, _)| *owner != realm);
        self.imports
            .borrow_mut()
            .retain(|_, (owner, _)| *owner != realm);
    }
}

impl ModuleLoader for ModuleTable {
    fn load_imported_module(
        self: Rc<Self>,
        _referrer: Referrer,
        request: ModuleRequest,
        _context: &RefCell<&mut Context>,
    ) -> impl Future<Output = JsResult<Module>> {
        let specifier = request.specifier().to_std_string_lossy();
        let message = format!("Failed to load \"{specifier}\": this host loads no modules");
        ready(Err(native_error(NativeErrorKind::TypeError, message).into()))
    }

    fn take_import_call(
        self: Rc<Self>,
        call: DynamicImport,
        context: &mut Context,
    ) -> JsResult<Option<DynamicImport>> {
        let Some(handler) = self.handler.borrow().clone() else {
            return Ok(Some(call));
        };
        let (realm, data) = match call.referrer() {
            Referrer::Module(module) => (module.realm(), Some(module.host_defined())),
            Referrer::Script(script) => (script.realm(), Some(script.host_defined())),
            Referrer::Realm(realm) => (realm, None),
        };
        let realm = realm_id(realm);
        let token = next(&self.next_import);
        let answer = handler(ImportCall {
            token,
            realm,
            origin: data
                .and_then(|data| data.get::<OriginRecord>())
                .map(|record| record.origin),
            request: describe(call.request()),
        });
        let result = match answer {
            ImportAnswer::Later => {
                self.imports.borrow_mut().insert(token, (realm, call));
                return Ok(None);
            },
            ImportAnswer::Module(id) => self.module(id).map_err(|error| {
                JsNativeError::error()
                    .with_message(error.to_string())
                    .into()
            }),
            ImportAnswer::Throw(value) => Err(JsError::from_opaque(value)),
            ImportAnswer::Fail(kind, message) => Err(native_error(kind, message).into()),
        };
        call.finish(result, context)?;
        Ok(None)
    }

    fn init_import_meta(
        self: Rc<Self>,
        import_meta: &JsObject,
        module: &Module,
        context: &mut Context,
    ) {
        let Some(record) = module.host_defined().get::<ModuleRecord>() else {
            return;
        };
        let properties = std::mem::take(&mut *record.meta.borrow_mut());
        for (name, value) in properties {
            let _ = import_meta.create_data_property(name, value, context);
        }
    }
}

fn realm_id(realm: &Realm) -> RealmId {
    realm
        .host_defined()
        .get::<RealmSlot>()
        .map_or(MAIN_REALM, |slot| slot.id)
}

fn describe(request: &ModuleRequest) -> ImportRequest {
    ImportRequest {
        specifier: request.specifier().to_std_string_lossy(),
        attributes: request
            .attributes()
            .iter()
            .map(|attribute| {
                (
                    attribute.key().to_std_string_lossy(),
                    attribute.value().to_std_string_lossy(),
                )
            })
            .collect(),
        phase: match request.phase() {
            SourcePhase::Source => ImportPhase::Source,
            _ => ImportPhase::Evaluation,
        },
    }
}

fn native_error(kind: NativeErrorKind, message: String) -> JsNativeError {
    match kind {
        NativeErrorKind::Error => JsNativeError::error(),
        NativeErrorKind::AggregateError => JsNativeError::aggregate(Vec::new()),
        NativeErrorKind::EvalError => JsNativeError::eval(),
        NativeErrorKind::RangeError => JsNativeError::range(),
        NativeErrorKind::ReferenceError => JsNativeError::reference(),
        NativeErrorKind::SyntaxError => JsNativeError::syntax(),
        NativeErrorKind::TypeError => JsNativeError::typ(),
        NativeErrorKind::URIError => JsNativeError::uri(),
    }
    .with_message(message)
}

fn table(cx: &BoaCallCx<'_>) -> Result<Rc<ModuleTable>, Failure> {
    cx.ctx
        .downcast_module_loader::<ModuleTable>()
        .ok_or_else(|| ModuleError::Engine("context has no module table".into()))
}

fn module(cx: &BoaCallCx<'_>, id: ModuleId) -> Result<Module, Failure> {
    table(cx)?.module(id)
}

fn thrown(cx: &mut BoaCallCx<'_>, error: JsError) -> Failure {
    match error.into_opaque(cx.ctx) {
        Ok(value) => ModuleError::Thrown(value),
        Err(error) => ModuleError::Engine(error.to_string()),
    }
}

fn host_data(origin: Option<ScriptOrigin>) -> HostDefined {
    let mut data: HostDefined = HostDefined::default();
    if let Some(origin) = origin {
        data.insert(OriginRecord { origin });
    }
    data
}

fn text<'a>(source: ScriptSource<'a>) -> Source<'a, impl ReadChar + use<'a>> {
    let text = Source::from_bytes(source.text);
    match source.url {
        Some(url) => text.with_path(Path::new(url)),
        None => text,
    }
}

pub(super) fn create(
    cx: &mut BoaCallCx<'_>,
    source: ScriptSource<'_>,
) -> Result<ModuleId, Failure> {
    let table = table(cx)?;
    let id = next(&table.next_module);
    let mut data = host_data(source.origin);
    data.insert(ModuleRecord {
        id,
        meta: GcRefCell::default(),
    });
    let module = Module::parse_with_host_defined(text(source), None, data, cx.ctx)
        .map_err(|error| thrown(cx, error))?;
    table
        .modules
        .borrow_mut()
        .insert(id, (realm_id_of(cx.ctx), module));
    Ok(id)
}

pub(super) fn set_meta(
    cx: &mut BoaCallCx<'_>,
    id: ModuleId,
    properties: Vec<(String, JsValue)>,
) -> Result<(), Failure> {
    let module = module(cx, id)?;
    let record = module
        .host_defined()
        .get::<ModuleRecord>()
        .ok_or(ModuleError::NoSuchModule(id))?;
    *record.meta.borrow_mut() = properties
        .into_iter()
        .map(|(name, value)| (JsString::from(name), value))
        .collect();
    Ok(())
}

pub(super) fn requests(
    cx: &mut BoaCallCx<'_>,
    id: ModuleId,
) -> Result<Vec<ImportRequest>, Failure> {
    let module = module(cx, id)?;
    Ok(module.requested_modules().map(describe).collect())
}

pub(super) fn answer(
    cx: &mut BoaCallCx<'_>,
    id: ModuleId,
    request: usize,
    answer: ModuleId,
) -> Result<(), Failure> {
    let answer = module(cx, answer)?;
    let module = module(cx, id)?;
    let request = module
        .requested_modules()
        .nth(request)
        .ok_or(ModuleError::NoSuchRequest(request))?;
    module.insert_loaded_module(request, &answer);
    Ok(())
}

fn load(cx: &mut BoaCallCx<'_>, module: &Module) -> Result<(), Failure> {
    match module.load(cx.ctx).state() {
        PromiseState::Fulfilled(_) => Ok(()),
        _ => Err(ModuleError::Engine("a module request has no answer".into())),
    }
}

pub(super) fn link(cx: &mut BoaCallCx<'_>, id: ModuleId) -> Result<(), Failure> {
    linked(cx, id).map(|_| ())
}

fn linked(cx: &mut BoaCallCx<'_>, id: ModuleId) -> Result<Module, Failure> {
    let module = module(cx, id)?;
    load(cx, &module)?;
    module.link(cx.ctx).map_err(|error| thrown(cx, error))?;
    Ok(module)
}

pub(super) fn evaluate(cx: &mut BoaCallCx<'_>, id: ModuleId) -> Result<JsValue, Failure> {
    let module = linked(cx, id)?;
    match module.evaluate(cx.ctx) {
        Ok(promise) => Ok(promise.into()),
        Err(error) => Err(thrown(cx, error)),
    }
}

pub(super) fn namespace(cx: &mut BoaCallCx<'_>, id: ModuleId) -> Result<JsValue, Failure> {
    let module = linked(cx, id)?;
    Ok(module.namespace(cx.ctx).into())
}

pub(super) fn export(
    cx: &mut BoaCallCx<'_>,
    id: ModuleId,
    name: &str,
) -> Result<ExportTarget, Failure> {
    let module = module(cx, id)?;
    load(cx, &module)?;
    let resolved = match module.resolve_exported_name(&JsString::from(name), cx.ctx) {
        Ok(resolved) => resolved,
        Err(ResolveExportError::NotFound) => return Ok(ExportTarget::Missing),
        Err(ResolveExportError::Ambiguous) => return Ok(ExportTarget::Ambiguous),
    };
    let target = resolved
        .module()
        .host_defined()
        .get::<ModuleRecord>()
        .ok_or_else(|| ModuleError::Engine("module is not the host's".into()))?
        .id;
    Ok(match resolved.binding_name() {
        BindingName::Name(name) => ExportTarget::Binding(target, name.to_std_string_lossy()),
        BindingName::Namespace => ExportTarget::Namespace(target),
        BindingName::Source => ExportTarget::Source(target),
    })
}

pub(super) fn clear_binding(
    cx: &mut BoaCallCx<'_>,
    id: ModuleId,
    binding: &str,
) -> Result<(), Failure> {
    linked(cx, id)?.uninitialize_binding(&JsString::from(binding));
    Ok(())
}

pub(super) fn set_source(
    cx: &mut BoaCallCx<'_>,
    id: ModuleId,
    source: &JsValue,
) -> Result<(), Failure> {
    let source = source
        .as_object()
        .ok_or_else(|| ModuleError::Engine("a module source must be an object".into()))?;
    module(cx, id)?.set_module_source(source);
    Ok(())
}

pub(super) fn abstract_module_source(cx: &mut BoaCallCx<'_>) -> JsValue {
    cx.ctx
        .intrinsics()
        .constructors()
        .abstract_module_source()
        .constructor()
        .into()
}

pub(super) fn release(cx: &mut BoaCallCx<'_>, id: ModuleId) {
    if let Ok(table) = table(cx) {
        table.modules.borrow_mut().remove(&id);
    }
}

pub(super) fn finish_import(
    cx: &mut BoaCallCx<'_>,
    token: ImportToken,
    result: Result<ModuleId, &JsValue>,
) -> Result<(), Failure> {
    let table = table(cx)?;
    let result = match result {
        Ok(id) => Ok(table.module(id)?),
        Err(error) => Err(JsError::from_opaque(error.clone())),
    };
    let (_, call) = table
        .imports
        .borrow_mut()
        .remove(&token)
        .ok_or(ModuleError::NoSuchImport(token))?;
    call.finish(result, cx.ctx)
        .map_err(|error| thrown(cx, error))
}

pub(super) fn run_script(
    cx: &mut BoaCallCx<'_>,
    source: ScriptSource<'_>,
) -> Result<JsValue, Failure> {
    let host_defined = host_data(source.origin);
    let script = Script::parse_with_host_defined(text(source), None, host_defined, cx.ctx)
        .map_err(|error| thrown(cx, error).before_running())?;
    script.evaluate(cx.ctx).map_err(|error| thrown(cx, error))
}

pub(super) fn make_error(cx: &mut BoaCallCx<'_>, kind: NativeErrorKind, message: &str) -> JsValue {
    native_error(kind, message.to_owned())
        .into_opaque(cx.ctx)
        .into()
}
