use script_engine_api::ScriptEngine;
use script_engine_boa::BoaEngine;

use super::conformance::{Harness, runtime};

pub struct Bole(pub BoaEngine);

impl Harness for Bole {
    fn after(source: &str) -> Self {
        let mut engine = BoaEngine::new().unwrap();
        engine.eval(source).unwrap();
        engine.use_wasm_runtime(runtime()).unwrap();
        engine.install_webassembly().unwrap();
        Self(engine)
    }

    fn try_eval(&mut self, source: &str) -> Result<String, String> {
        let value = self.0.eval(source).map_err(|e| e.to_string())?;
        self.0.value_to_string(&value).map_err(|e| e.to_string())
    }

    fn pump(&mut self) {
        self.0.pump_microtasks();
    }

    fn set_fuel(&mut self, fuel: Option<u64>) {
        self.0.set_wasm_fuel(fuel).unwrap();
    }

    fn collect(&mut self) {
        for _ in 0..3 {
            self.0.force_gc();
            self.0.pump_microtasks();
        }
    }

    fn stats(&mut self) -> genet_wasm::Stats {
        self.0.wasm_stats().expect("WebAssembly is installed")
    }
}
