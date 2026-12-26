#![deny(unsafe_code)]

mod address;
mod answer;
mod exceptions;
mod fixed;
mod glob;
#[cfg(feature = "script")]
mod script;
#[cfg(feature = "system")]
mod system;

pub use address::read_proxy;
pub use answer::read_answer;
pub use exceptions::Exceptions;
pub use fixed::FixedProxies;
#[cfg(feature = "script")]
pub use script::ScriptProxies;
#[cfg(feature = "system")]
pub use system::{SystemProxies, SystemSettings};
