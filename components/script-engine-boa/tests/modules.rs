#[path = "../../script-engine-api/conformance/mod.rs"]
mod conformance;

use script_engine_boa::BoaEngine;

conformance::module_tests!(BoaEngine);
