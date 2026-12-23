#![allow(dead_code)]

pub mod calls;
pub mod entities;
pub mod exceptions;
pub mod freeing;
pub mod objects;
pub mod promises;
pub mod strings;
pub mod suite;
pub mod wide;

use std::cell::Cell;

use genet_wasm::RuntimeKind;

thread_local! {
    static RUNTIME: Cell<RuntimeKind> = const { Cell::new(RuntimeKind::Wasmi) };
}

pub fn runtime() -> RuntimeKind {
    RUNTIME.get()
}

pub fn use_runtime(kind: RuntimeKind) {
    RUNTIME.set(kind);
}

pub fn has_wasm3() -> bool {
    runtime() == RuntimeKind::Wasmtime
}

pub fn has_pauses() -> bool {
    runtime() == RuntimeKind::Wasmi
}

pub fn on_each_runtime(test: fn()) {
    for kind in RuntimeKind::ALL {
        eprintln!("on {}", kind.name());
        use_runtime(*kind);
        test();
    }
}

pub trait Harness: Sized {
    fn after(source: &str) -> Self;
    fn try_eval(&mut self, source: &str) -> Result<String, String>;
    fn pump(&mut self);
    fn set_fuel(&mut self, fuel: Option<u64>);
    fn collect(&mut self);
    fn stats(&mut self) -> genet_wasm::Stats;

    fn new() -> Self {
        Self::after("")
    }

    fn with_module(wat: &str) -> Self {
        let mut engine = Self::new();
        engine.eval(&bytes_script(wat));
        engine
    }

    fn run(&mut self, body: &str) -> String {
        self.try_eval(&run_script(body))
            .expect("the wrapper catches")
    }

    fn eval(&mut self, source: &str) {
        self.try_eval(source).expect("script evaluates");
    }
}

pub fn bytes_script(wat: &str) -> String {
    let bytes = wat::parse_str(wat).expect("test module parses");
    let list: Vec<String> = bytes.iter().map(u8::to_string).collect();
    format!("globalThis.bytes = new Uint8Array([{}]);", list.join(","))
}

pub fn run_script(body: &str) -> String {
    format!(
        "(() => {{ try {{ return String((() => {{ {body} }})()); }} \
         catch (e) {{ return 'threw ' + (e && e.name) + ': ' + (e && e.message); }} }})()"
    )
}

#[allow(unused_macros)]
macro_rules! conformance_tests {
    ($harness:ty) => {
        #[test]
        fn an_export_calls_an_imported_script_function() {
            conformance::on_each_runtime(conformance::calls::an_export_calls_an_imported_script_function::<$harness>);
        }
        #[test]
        fn i64_crosses_as_bigint_both_ways() {
            conformance::on_each_runtime(conformance::calls::i64_crosses_as_bigint_both_ways::<$harness>);
        }
        #[test]
        fn compile_link_and_runtime_errors_have_their_classes() {
            conformance::on_each_runtime(conformance::calls::compile_link_and_runtime_errors_have_their_classes::<$harness>);
        }
        #[test]
        fn a_runaway_module_is_cut_off_and_the_engine_survives() {
            conformance::on_each_runtime(conformance::calls::a_runaway_module_is_cut_off_and_the_engine_survives::<$harness>);
        }
        #[test]
        fn script_called_from_wasm_can_call_back_into_the_same_instance() {
            conformance::on_each_runtime(conformance::calls::script_called_from_wasm_can_call_back_into_the_same_instance::<$harness>);
        }
        #[test]
        fn an_import_exception_passes_through_and_the_store_survives() {
            conformance::on_each_runtime(conformance::calls::an_import_exception_passes_through_and_the_store_survives::<$harness>);
        }
        #[test]
        fn a_start_function_calls_script_during_instantiation() {
            conformance::on_each_runtime(conformance::calls::a_start_function_calls_script_during_instantiation::<$harness>);
        }
        #[test]
        fn an_import_reached_without_a_wasm_frame_returns_its_result() {
            conformance::on_each_runtime(conformance::calls::an_import_reached_without_a_wasm_frame_returns_its_result::<$harness>);
        }
        #[test]
        fn the_namespace_and_its_promises() {
            conformance::on_each_runtime(conformance::calls::the_namespace_and_its_promises::<$harness>);
        }
        #[test]
        fn an_exported_memory_buffer_is_the_linear_memory() {
            conformance::on_each_runtime(conformance::calls::an_exported_memory_buffer_is_the_linear_memory::<$harness>);
        }
        #[test]
        fn growth_from_wasm_detaches_the_old_buffer() {
            conformance::on_each_runtime(conformance::calls::growth_from_wasm_detaches_the_old_buffer::<$harness>);
        }
        #[test]
        fn growth_from_script_detaches_even_by_zero_pages() {
            conformance::on_each_runtime(conformance::calls::growth_from_script_detaches_even_by_zero_pages::<$harness>);
        }
        #[test]
        fn a_memory_made_by_script_is_imported_and_exported_as_itself() {
            conformance::on_each_runtime(conformance::calls::a_memory_made_by_script_is_imported_and_exported_as_itself::<$harness>);
        }
        #[test]
        fn memory_moved_under_a_suspended_call_is_seen_by_both_sides() {
            conformance::on_each_runtime(conformance::calls::memory_moved_under_a_suspended_call_is_seen_by_both_sides::<$harness>);
        }
        #[test]
        fn an_empty_memory_has_an_empty_buffer_until_it_grows() {
            conformance::on_each_runtime(conformance::calls::an_empty_memory_has_an_empty_buffer_until_it_grows::<$harness>);
        }
        #[test]
        fn globals_cross_both_ways() {
            conformance::on_each_runtime(conformance::entities::globals_cross_both_ways::<$harness>);
        }
        #[test]
        fn a_table_holds_functions_with_their_identity() {
            conformance::on_each_runtime(conformance::entities::a_table_holds_functions_with_their_identity::<$harness>);
        }
        #[test]
        fn externref_keeps_the_script_value() {
            conformance::on_each_runtime(conformance::entities::externref_keeps_the_script_value::<$harness>);
        }
        #[test]
        fn multi_value_crosses_both_ways() {
            conformance::on_each_runtime(conformance::entities::multi_value_crosses_both_ways::<$harness>);
        }
        #[test]
        fn a_wasm_function_imported_elsewhere_is_linked_and_checked() {
            conformance::on_each_runtime(conformance::entities::a_wasm_function_imported_elsewhere_is_linked_and_checked::<$harness>);
        }
        #[test]
        fn one_function_exported_twice_is_one_script_function() {
            conformance::on_each_runtime(conformance::entities::one_function_exported_twice_is_one_script_function::<$harness>);
        }
        #[test]
        fn imports_and_exports_keep_the_module_order() {
            conformance::on_each_runtime(conformance::entities::imports_and_exports_keep_the_module_order::<$harness>);
        }
        #[test]
        fn instantiating_a_module_reads_imports_at_once() {
            conformance::on_each_runtime(conformance::entities::instantiating_a_module_reads_imports_at_once::<$harness>);
        }
        #[test]
        fn a_resizable_buffer_follows_its_memory() {
            conformance::on_each_runtime(conformance::entities::a_resizable_buffer_follows_its_memory::<$harness>);
        }
        #[test]
        fn empty_resizable_buffers_stay_apart() {
            conformance::on_each_runtime(conformance::entities::empty_resizable_buffers_stay_apart::<$harness>);
        }
        #[test]
        fn a_memory_without_a_maximum_has_no_resizable_buffer() {
            conformance::on_each_runtime(conformance::entities::a_memory_without_a_maximum_has_no_resizable_buffer::<$harness>);
        }
        #[test]
        fn compiled_and_dropped_modules_stay_bounded() {
            conformance::on_each_runtime(conformance::freeing::compiled_and_dropped_modules_stay_bounded::<$harness>);
        }
        #[test]
        fn externrefs_in_a_loop_stay_bounded() {
            conformance::on_each_runtime(conformance::freeing::externrefs_in_a_loop_stay_bounded::<$harness>);
        }
        #[test]
        fn a_collection_during_a_call_leaves_the_call_alone() {
            conformance::on_each_runtime(conformance::freeing::a_collection_during_a_call_leaves_the_call_alone::<$harness>);
        }
        #[test]
        fn an_object_crossing_again_reuses_its_slot() {
            conformance::on_each_runtime(conformance::freeing::an_object_crossing_again_reuses_its_slot::<$harness>);
        }
        #[test]
        fn wasm_keeps_an_object_script_dropped() {
            conformance::on_each_runtime(conformance::freeing::wasm_keeps_an_object_script_dropped::<$harness>);
        }
        #[test]
        fn an_import_closing_over_its_own_instance_is_collected() {
            conformance::on_each_runtime(conformance::freeing::an_import_closing_over_its_own_instance_is_collected::<$harness>);
        }
        #[test]
        fn the_store_is_rebuilt_once_nothing_is_live() {
            conformance::on_each_runtime(conformance::freeing::the_store_is_rebuilt_once_nothing_is_live::<$harness>);
        }
        #[test]
        fn a_buffer_holds_the_store_and_its_memory() {
            conformance::on_each_runtime(conformance::freeing::a_buffer_holds_the_store_and_its_memory::<$harness>);
        }
        #[test]
        fn v128_throws_a_type_error_at_the_boundary() {
            conformance::on_each_runtime(conformance::wide::v128_throws_a_type_error_at_the_boundary::<$harness>);
        }
        #[test]
        fn simd_runs_inside_a_module() {
            conformance::on_each_runtime(conformance::wide::simd_runs_inside_a_module::<$harness>);
        }
        #[test]
        fn an_i64_memory_uses_bigints() {
            conformance::on_each_runtime(conformance::wide::an_i64_memory_uses_bigints::<$harness>);
        }
        #[test]
        fn an_i64_table_uses_bigints() {
            conformance::on_each_runtime(conformance::wide::an_i64_table_uses_bigints::<$harness>);
        }
        #[test]
        fn an_i32_memory_and_table_refuse_bigints() {
            conformance::on_each_runtime(conformance::wide::an_i32_memory_and_table_refuse_bigints::<$harness>);
        }
        #[test]
        fn an_exception_carries_its_payload_both_ways() {
            conformance::on_each_runtime(conformance::exceptions::an_exception_carries_its_payload_both_ways::<$harness>);
        }
        #[test]
        fn an_exception_passing_through_wasm_is_the_same_object() {
            conformance::on_each_runtime(conformance::exceptions::an_exception_passing_through_wasm_is_the_same_object::<$harness>);
        }
        #[test]
        fn a_value_thrown_by_script_comes_out_as_itself() {
            conformance::on_each_runtime(conformance::exceptions::a_value_thrown_by_script_comes_out_as_itself::<$harness>);
        }
        #[test]
        fn wasm_errors_crossing_script_are_script_values_to_wasm() {
            conformance::on_each_runtime(conformance::exceptions::wasm_errors_crossing_script_are_script_values_to_wasm::<$harness>);
        }
        #[test]
        fn exception_methods_check_their_arguments() {
            conformance::on_each_runtime(conformance::exceptions::exception_methods_check_their_arguments::<$harness>);
        }
        #[test]
        fn an_exception_keeps_a_stack_only_when_asked() {
            conformance::on_each_runtime(conformance::exceptions::an_exception_keeps_a_stack_only_when_asked::<$harness>);
        }
        #[test]
        fn a_wasm_object_is_one_opaque_script_object() {
            conformance::on_each_runtime(conformance::objects::a_wasm_object_is_one_opaque_script_object::<$harness>);
        }
        #[test]
        fn a_reference_parameter_takes_only_its_type() {
            conformance::on_each_runtime(conformance::objects::a_reference_parameter_takes_only_its_type::<$harness>);
        }
        #[test]
        fn small_integers_cross_as_i31() {
            conformance::on_each_runtime(conformance::objects::small_integers_cross_as_i31::<$harness>);
        }
        #[test]
        fn a_typed_function_reference_is_checked() {
            conformance::on_each_runtime(conformance::objects::a_typed_function_reference_is_checked::<$harness>);
        }
        #[test]
        fn a_table_of_wasm_objects() {
            conformance::on_each_runtime(conformance::objects::a_table_of_wasm_objects::<$harness>);
        }
        #[test]
        fn values_wasm_drops_are_let_go() {
            conformance::on_each_runtime(conformance::objects::values_wasm_drops_are_let_go::<$harness>);
        }
        #[test]
        fn string_builtins_do_what_strings_do() {
            conformance::on_each_runtime(conformance::strings::string_builtins_do_what_strings_do::<$harness>);
        }
        #[test]
        fn string_builtins_trap_on_what_is_not_a_string() {
            conformance::on_each_runtime(conformance::strings::string_builtins_trap_on_what_is_not_a_string::<$harness>);
        }
        #[test]
        fn builtins_and_constants_are_asked_for_when_compiling() {
            conformance::on_each_runtime(conformance::strings::builtins_and_constants_are_asked_for_when_compiling::<$harness>);
        }
        #[test]
        fn a_builtin_of_the_wrong_type_does_not_validate() {
            conformance::on_each_runtime(conformance::strings::a_builtin_of_the_wrong_type_does_not_validate::<$harness>);
        }
        #[test]
        fn string_constants_work_as_plain_externrefs() {
            conformance::on_each_runtime(conformance::strings::string_constants_work_as_plain_externrefs::<$harness>);
        }
        #[test]
        fn a_call_waits_for_a_promise_and_carries_on() {
            conformance::on_each_runtime(conformance::promises::a_call_waits_for_a_promise_and_carries_on::<$harness>);
        }
        #[test]
        fn calls_that_wait_finish_in_any_order() {
            conformance::on_each_runtime(conformance::promises::calls_that_wait_finish_in_any_order::<$harness>);
        }
        #[test]
        fn a_rejection_comes_out_of_the_promise() {
            conformance::on_each_runtime(conformance::promises::a_rejection_comes_out_of_the_promise::<$harness>);
        }
        #[test]
        fn only_a_promising_call_can_wait() {
            conformance::on_each_runtime(conformance::promises::only_a_promising_call_can_wait::<$harness>);
        }
        #[test]
        fn promising_and_suspending_check_their_arguments() {
            conformance::on_each_runtime(conformance::promises::promising_and_suspending_check_their_arguments::<$harness>);
        }
        #[test]
        fn a_call_that_can_never_go_on_is_let_go() {
            conformance::on_each_runtime(conformance::promises::a_call_that_can_never_go_on_is_let_go::<$harness>);
        }
    };
}
#[allow(unused_imports)]
pub(crate) use conformance_tests;
