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
pub use script::{Imports, Refusal, Thrown, WasmHost, wasm_host};
pub use value::{Arg, Fault, Ret, Val};

pub const BOOTSTRAP: &str = concat!(
    include_str!("bootstrap.js"),
    include_str!("bootstrap_values.js"),
    include_str!("bootstrap_namespace.js"),
);

pub const ENGINE: [(&str, u32); 5] = [
    ("Instantiate", 3),
    ("Call", 3),
    ("MemoryBuffer", 2),
    ("Detach", 1),
    ("Repoint", 2),
];

pub const PAGE: u64 = 65536;
