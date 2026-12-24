mod builtins;
mod handles;
mod host;
mod json;
mod memory;
mod natives;
mod runtime;
mod script;
mod sections;
mod slab;
mod types;
mod value;

pub use handles::Stats;
pub use natives::PLAIN;
pub use script::{
    Imports, Refusal, RuntimeKind, Thrown, WasmHost, default_runtime, set_default_runtime,
    wasm_host, wasm_host_on,
};
pub use value::{Arg, Fault, Ret, Val};

pub const BOOTSTRAP: &str = concat!(
    include_str!("bootstrap.js"),
    include_str!("bootstrap_types.js"),
    include_str!("bootstrap_functions.js"),
    include_str!("bootstrap_strings.js"),
    include_str!("bootstrap_classes.js"),
    include_str!("bootstrap_promises.js"),
    include_str!("bootstrap_modules.js"),
    include_str!("bootstrap_namespace.js"),
);

pub const ENGINE: [(&str, u32); 9] = [
    ("Instantiate", 3),
    ("Call", 3),
    ("Start", 3),
    ("Resume", 3),
    ("MemoryBuffer", 2),
    ("Detach", 1),
    ("Repoint", 2),
    ("Shared", 1),
    ("AbstractModuleSource", 0),
];

pub const PAGE: u64 = 65536;
