use std::sync::OnceLock;

use ::wasmtime::{Config, Engine};

use super::message;

fn build(metered: bool) -> Result<Engine, String> {
    let mut config = Config::new();
    config
        .consume_fuel(metered)
        .wasm_backtrace_max_frames(None)
        .shared_memory(true)
        .wasm_threads(true)
        .wasm_function_references(true)
        .wasm_gc(true)
        .wasm_exceptions(true)
        .wasm_tail_call(true)
        .wasm_extended_const(true)
        .wasm_multi_memory(true)
        .wasm_memory64(true)
        .wasm_simd(true)
        .wasm_relaxed_simd(true);
    Engine::new(&config).map_err(message)
}

pub fn engine(metered: bool) -> Result<Engine, String> {
    static ENGINES: [OnceLock<Result<Engine, String>>; 2] = [OnceLock::new(), OnceLock::new()];
    ENGINES[usize::from(metered)]
        .get_or_init(|| build(metered))
        .clone()
}
