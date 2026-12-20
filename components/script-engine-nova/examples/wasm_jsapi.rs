#[path = "../../genet-wasm/conformance/mod.rs"]
mod conformance;
#[path = "../tests/harness/mod.rs"]
mod harness;

fn main() {
    conformance::suite::main::<harness::Vano>();
}
