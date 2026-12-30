#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod a11y;
pub mod args;
#[cfg(not(target_arch = "wasm32"))]
pub mod fetch;
#[cfg(not(target_arch = "wasm32"))]
pub use genet_source_owner as local_source;
pub mod mutate;
#[cfg(not(target_arch = "wasm32"))]
pub mod receipt;
#[cfg(not(target_arch = "wasm32"))]
pub mod shell;
pub mod timing;
#[cfg(any(target_arch = "wasm32", test))]
mod wheel;
#[cfg(target_arch = "wasm32")]
pub mod web;
