pub mod entities;
pub mod handles;
pub mod host;
pub mod json;
pub mod memory;
pub mod sections;
pub mod slab;

pub use handles::{BUFFER_KIND, EXTERN_KIND, INSTANCE_KIND, MODULE_KIND, Stats};
pub use host::{ImportCall, ImportValue, WasmHost};
pub use wasmi;

pub const BOOTSTRAP: &str = concat!(
    include_str!("bootstrap.js"),
    include_str!("bootstrap_values.js"),
    include_str!("bootstrap_namespace.js"),
);

pub const NATIVES: [(&str, u32); 31] = [
    ("Compile", 1),
    ("Describe", 1),
    ("Instantiate", 3),
    ("ExportOf", 3),
    ("Signature", 1),
    ("Call", 3),
    ("TrapMessage", 0),
    ("ResultAt", 1),
    ("Stage", 0),
    ("FuncNew", 3),
    ("CustomSection", 3),
    ("MemoryNew", 2),
    ("MemoryGrow", 2),
    ("MemoryBuffer", 2),
    ("MemoryType", 1),
    ("Stale", 1),
    ("Detach", 1),
    ("Repoint", 2),
    ("Retain", 2),
    ("Release", 3),
    ("Extern", 0),
    ("GlobalNew", 3),
    ("GlobalGet", 1),
    ("GlobalSet", 2),
    ("GlobalType", 1),
    ("TableNew", 4),
    ("TableGet", 2),
    ("TableSet", 3),
    ("TableGrow", 3),
    ("TableLength", 1),
    ("TableType", 1),
];

pub const PAGE: u64 = 65536;
