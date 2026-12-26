#![allow(dead_code)]

pub mod imports;
pub mod modules;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use script_engine_api::{
    Budget, CallCx, ImportAnswer, ImportCall, MAIN_REALM, ModuleError, ModuleId, NativeFn, RealmId,
    ScriptEngine, ScriptSource,
};

type Entry<E> = Box<dyn for<'a> FnOnce(&mut <E as ScriptEngine>::CallCx<'a>)>;

struct State<E: ScriptEngine> {
    entries: RefCell<Vec<Entry<E>>>,
}

struct Enter;

impl<E: ScriptEngine + 'static> NativeFn<E> for Enter {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let state = cx
            .host_data()
            .and_then(|data| data.downcast::<State<E>>().ok())
            .expect("the host's state");
        let entry = state.entries.borrow_mut().pop().expect("an entry");
        entry(cx);
        Ok(cx.undefined())
    }
}

pub struct Host<E: ScriptEngine> {
    pub engine: E,
    state: Rc<State<E>>,
}

impl<E: ScriptEngine + 'static> Host<E> {
    pub fn new() -> Self {
        let mut engine = E::new().expect("an engine");
        let state = Rc::new(State::<E> {
            entries: RefCell::default(),
        });
        engine.set_host_data(state.clone());
        engine.set_function::<Enter>("enter", 0).expect("a native");
        let mut host = Self { engine, state };
        host.eval("globalThis.lines = []; globalThis.log = line => { lines.push(String(line)); };");
        host
    }

    pub fn child(&mut self) -> RealmId {
        let realm = self.engine.create_realm().expect("a realm");
        self.engine
            .set_host_data_in_realm(realm, self.state.clone())
            .expect("host data");
        self.engine
            .set_function_in_realm::<Enter>(realm, "enter", 0)
            .expect("a native");
        for name in ["lines", "log"] {
            let value = self.engine.eval(name).expect("a global");
            self.engine
                .set_global_in_realm(realm, name, &value)
                .expect("a global");
        }
        realm
    }

    pub fn enter<R: 'static>(
        &mut self,
        body: impl for<'a> FnOnce(&mut E::CallCx<'a>) -> R + 'static,
    ) -> R {
        self.enter_realm(MAIN_REALM, body)
    }

    pub fn enter_realm<R: 'static>(
        &mut self,
        realm: RealmId,
        body: impl for<'a> FnOnce(&mut E::CallCx<'a>) -> R + 'static,
    ) -> R {
        let result = self.when_entered(body);
        self.engine
            .eval_in_realm(realm, "enter()")
            .expect("the native returns");
        self.engine.force_gc();
        let result = result.borrow_mut().take();
        result.expect("the native ran")
    }

    pub fn when_entered<R: 'static>(
        &mut self,
        body: impl for<'a> FnOnce(&mut E::CallCx<'a>) -> R + 'static,
    ) -> Rc<RefCell<Option<R>>> {
        let result = Rc::new(RefCell::new(None));
        let slot = result.clone();
        let entry: Entry<E> = Box::new(move |cx| {
            *slot.borrow_mut() = Some(body(cx));
        });
        self.state.entries.borrow_mut().push(entry);
        result
    }

    pub fn eval(&mut self, source: &str) -> String {
        self.eval_in(MAIN_REALM, source)
    }

    pub fn eval_in(&mut self, realm: RealmId, source: &str) -> String {
        let value = self
            .engine
            .eval_in_realm(realm, source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        self.engine.value_to_string(&value).expect("a string")
    }

    pub fn pump(&mut self) {
        self.engine.pump(Budget::Unbounded);
        assert_eq!(self.engine.take_pump_error(), None);
        self.engine.force_gc();
    }

    pub fn lines(&mut self) -> String {
        self.eval("lines.splice(0).join()")
    }

    pub fn module(&mut self, text: &str) -> ModuleId {
        self.module_in(MAIN_REALM, text)
    }

    pub fn module_in(&mut self, realm: RealmId, text: &str) -> ModuleId {
        let text = text.to_owned();
        self.enter_realm(realm, move |cx| {
            let source = ScriptSource {
                text: &text,
                ..ScriptSource::default()
            };
            E::create_module_from_call(cx, source)
                .unwrap_or_else(|error| panic!("{text}: {}", Self::describe(cx, error)))
        })
    }

    pub fn graph(&mut self, sources: &[(&str, &str)]) -> HashMap<String, ModuleId> {
        let modules: HashMap<String, ModuleId> = sources
            .iter()
            .map(|(name, text)| ((*name).to_owned(), self.module(text)))
            .collect();
        for id in modules.values().copied() {
            let modules = modules.clone();
            self.enter(move |cx| {
                let requests = E::module_requests_from_call(cx, id).unwrap();
                for (index, request) in requests.iter().enumerate() {
                    if let Some(answer) = modules.get(&request.specifier) {
                        E::answer_module_request_from_call(cx, id, index, *answer).unwrap();
                    }
                }
            });
        }
        modules
    }

    pub fn link(&mut self, id: ModuleId) -> Result<(), ModuleError<E::Value>> {
        self.enter(move |cx| E::link_module_from_call(cx, id))
    }

    pub fn start(&mut self, id: ModuleId, name: &str) {
        self.link(id)
            .unwrap_or_else(|_| panic!("{name} should link"));
        let promise = self
            .enter(move |cx| E::evaluate_module_from_call(cx, id))
            .unwrap_or_else(|_| panic!("{name} should start"));
        self.engine.set_global("promise", &promise).unwrap();
        self.eval(&format!(
            "promise.then(() => log('{name} done'), error => {{
                 globalThis.failure = error;
                 log('{name} failed');
             }});"
        ));
    }

    pub fn thrown(&mut self, result: Result<(), ModuleError<E::Value>>, name: &str) {
        let Err(ModuleError::Thrown(value)) = result else {
            panic!("{name} should have thrown");
        };
        self.engine.set_global(name, &value).unwrap();
    }

    pub fn on_import(&mut self, answer: impl Fn(ImportCall) -> ImportAnswer<E::Value> + 'static) {
        assert!(self.engine.set_import_handler(Some(Rc::new(answer))));
    }

    pub fn describe(cx: &mut E::CallCx<'_>, error: ModuleError<E::Value>) -> String {
        match error {
            ModuleError::Thrown(value) | ModuleError::Unparsed(value) => {
                cx.value_to_string(&value).unwrap_or_default()
            },
            other => other.to_string(),
        }
    }
}

macro_rules! module_tests {
    ($engine:ty) => {
        conformance::module_tests!(@each $engine, modules,
            requests_keep_their_order_and_details
            a_cycle_runs_once_in_order
            a_missing_export_is_a_syntax_error
            a_request_without_an_answer_is_reported
            a_thrown_value_keeps_its_identity
            importers_wait_for_top_level_await
            a_namespace_is_live
            a_running_module_has_its_namespace
            exports_are_resolved_to_their_module
            a_binding_can_be_cleared
            import_meta_gets_the_properties_of_the_host
            a_source_is_imported_without_running_the_module
            released_modules_are_collected
            a_discarded_realm_takes_its_modules_along
            a_parse_error_is_a_thrown_syntax_error
        );
        conformance::module_tests!(@each $engine, imports,
            an_import_is_answered_at_once
            an_import_is_answered_later
            a_refused_import_gets_an_error_of_its_realm
            an_import_can_reject_with_a_value
            both_answers_take_the_same_number_of_turns
            an_import_knows_where_its_code_comes_from
            an_import_carries_attributes_and_phase
            an_import_of_a_source_gets_the_object
            an_open_import_dies_with_its_realm
            scripts_share_their_top_level_declarations
            a_script_error_is_the_thrown_value
            errors_are_made_in_the_current_realm
        );
    };
    (@each $engine:ty, $module:ident, $($name:ident)*) => {
        $(
            #[test]
            fn $name() {
                conformance::$module::$name::<$engine>();
            }
        )*
    };
}

pub(crate) use module_tests;
