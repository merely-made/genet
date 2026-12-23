use script_engine_api::{
    CallCx, ExportTarget, ImportPhase, ModuleId, NativeFn, ScriptEngine, ScriptSource,
};

use super::{Dependency, Held, Loader, ModuleState, ModuleType, Page, ScriptIndex};
use crate::agent_cluster::AgentCluster;
use crate::{Surface, SurfaceError, mime};

const PLACES: usize = 1 << 20;

pub(super) enum Content {
    JavaScript(String),
    Json(String),
    Text(String),
    Wasm(Vec<u8>),
}

struct Written<V> {
    text: String,
    private: Option<(&'static str, V)>,
    source: Option<V>,
}

impl Content {
    pub(super) fn of(
        kind: ModuleType,
        essence: Option<&str>,
        body: Vec<u8>,
    ) -> Result<Self, String> {
        let text = |body: &[u8]| {
            let text = encoding_rs::UTF_8.decode_with_bom_removal(body).0;
            text.into_owned()
        };
        match (kind, essence) {
            (ModuleType::Text, _) => Ok(Self::Text(text(&body))),
            (ModuleType::JavaScript, Some("application/wasm")) => Ok(Self::Wasm(body)),
            (ModuleType::JavaScript, Some(essence)) if mime::is_javascript(essence) => {
                Ok(Self::JavaScript(text(&body)))
            },
            (ModuleType::Json, Some(essence)) if mime::is_json(essence) => {
                Ok(Self::Json(text(&body)))
            },
            (_, Some(essence)) => Err(format!("its MIME type is {essence}")),
            (_, None) => Err("it has no MIME type".to_owned()),
        }
    }
}

impl ModuleState {
    fn answer_to(&self, importer: ScriptIndex, specifier: &str) -> Option<ModuleId> {
        let answered = |known: &&Dependency| {
            known.request.specifier == specifier && known.request.phase == ImportPhase::Evaluation
        };
        let dependencies = &self.scripts.get(importer)?.dependencies;
        let target = dependencies.iter().find(answered)?.target?;
        self.scripts[target].record
    }

    fn place_of_export(&self, module: ModuleId, binding: &str) -> Option<usize> {
        let script = self.wasm.get(&module)?;
        let place: usize = binding.strip_prefix('e')?.parse().ok()?;
        Some(script * PLACES + place)
    }
}

impl<'cx, E: ScriptEngine + 'cx> Loader<'_, 'cx, E> {
    pub(super) fn compile(
        &mut self,
        script: ScriptIndex,
        content: Content,
        url: &str,
        origin: u64,
    ) -> Result<(), Held> {
        let written = self.write(script, content)?;
        let source = ScriptSource {
            text: &written.text,
            url: Some(url),
            origin: Some(origin),
        };
        let record = match E::create_module_from_call(self.cx, source) {
            Ok(record) => record,
            Err(error) => return Err(Held::new(self.thrown(error))),
        };
        let is_wasm = written.source.is_some();
        if let Some(source) = written.source {
            let _ = E::set_module_source_from_call(self.cx, record, &source);
        }
        let meta = match written.private {
            Some((name, value)) => vec![(name.to_owned(), value)],
            None => self.import_meta(url, origin),
        };
        let _ = E::set_import_meta_from_call(self.cx, record, meta);
        let requests = E::module_requests_from_call(self.cx, record).unwrap_or_default();
        let mut modules = self.page.modules();
        if is_wasm {
            modules.wasm.insert(record, script);
        }
        let script = &mut modules.scripts[script];
        script.record = Some(record);
        script.dependencies = requests
            .into_iter()
            .map(|request| Dependency {
                request,
                key: None,
                target: None,
            })
            .collect();
        Ok(())
    }

    fn write(&mut self, script: ScriptIndex, content: Content) -> Result<Written<E::Value>, Held> {
        let (kind, content) = match content {
            Content::JavaScript(text) => {
                return Ok(Written {
                    text,
                    private: None,
                    source: None,
                });
            },
            Content::Json(text) => ("json", text),
            Content::Text(text) => ("text", text),
            Content::Wasm(bytes) => {
                let length = bytes.len().to_string();
                self.page.modules().bytes = bytes;
                ("wasm", length)
            },
        };
        let is_wasm = kind == "wasm";
        let text = self
            .hook("__moduleMake", &[kind, &content, &script.to_string()])
            .and_then(|text| self.cx.value_to_string(&text))
            .unwrap_or_default();
        if text.is_empty() {
            return Err(Held::new(self.made("error")));
        }
        Ok(Written {
            text,
            private: Some((if is_wasm { "m" } else { "v" }, self.made("value"))),
            source: is_wasm.then(|| self.made("source")),
        })
    }

    fn made(&mut self, part: &str) -> E::Value {
        match self.hook("__moduleMade", &[part]) {
            Ok(value) => value,
            Err(_) => self.cx.undefined(),
        }
    }
}

fn index<E: ScriptEngine>(cx: &mut E::CallCx<'_>, at: usize) -> Result<ScriptIndex, E::Error> {
    let index = cx.arg(at);
    Ok(cx
        .value_to_string(&index)?
        .parse()
        .unwrap_or(ScriptIndex::MAX))
}

fn record_argument<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Option<ModuleId>, E::Error> {
    let script = index::<E>(cx, 0)?;
    Ok(Page::current(cx).and_then(|page| page.modules().scripts.get(script)?.record))
}

struct ModuleBytes;

impl<E: ScriptEngine> NativeFn<E> for ModuleBytes {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = cx.arg(0);
        if let Some(page) = Page::current(cx) {
            let bytes = std::mem::take(&mut page.modules().bytes);
            cx.write_byte_array(&target, &bytes)?;
        }
        Ok(cx.undefined())
    }
}

struct FindExport;

impl<E: ScriptEngine> NativeFn<E> for FindExport {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let importer = index::<E>(cx, 0)?;
        let (specifier, name) = (cx.arg(1), cx.arg(2));
        let specifier = cx.value_to_string(&specifier)?;
        let name = cx.value_to_string(&name)?;
        let page = Page::current(cx);
        let target = page
            .as_ref()
            .and_then(|page| page.modules().answer_to(importer, &specifier));
        let place = target
            .and_then(|target| E::module_export_from_call(cx, target, &name).ok())
            .and_then(|export| match export {
                ExportTarget::Binding(module, binding) => {
                    page?.modules().place_of_export(module, &binding)
                },
                _ => None,
            });
        cx.make_string(&place.map_or_else(|| "-1".to_owned(), |place| place.to_string()))
    }
}

struct HideExport;

impl<E: ScriptEngine> NativeFn<E> for HideExport {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let record = record_argument::<E>(cx)?;
        let place = index::<E>(cx, 1)?;
        if let Some(record) = record {
            let _ = E::clear_module_binding_from_call(cx, record, &format!("e{place}"));
        }
        Ok(cx.undefined())
    }
}

struct ModuleNamespace;

impl<E: ScriptEngine> NativeFn<E> for ModuleNamespace {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let record = record_argument::<E>(cx)?;
        let namespace = record.and_then(|record| E::module_namespace_from_call(cx, record).ok());
        Ok(namespace.unwrap_or_else(|| cx.undefined()))
    }
}

pub(super) fn install<E: ScriptEngine>(
    engine: &mut Surface<'_, '_, E>,
) -> Result<(), SurfaceError<E::Error>> {
    engine.set_function::<ModuleBytes>("__moduleBytes", 1)?;
    engine.set_function::<FindExport>("__moduleFindExport", 3)?;
    engine.set_function::<HideExport>("__moduleHideExport", 2)?;
    engine.set_function::<ModuleNamespace>("__moduleNamespace", 1)?;
    engine.set_function::<AgentCluster>("__moduleCluster", 0)
}
