#![cfg(all(feature = "wasm", not(target_family = "wasm")))]

#[path = "../../genet-wasm/conformance/mod.rs"]
mod conformance;

#[path = "harness/mod.rs"]
mod harness;

use harness::Bole;

conformance::conformance_tests!(Bole);
