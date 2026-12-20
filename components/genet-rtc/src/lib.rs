#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub use rtc;

#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub mod udp;

#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub mod resolve;

#[cfg(all(feature = "dns", not(target_arch = "wasm32")))]
pub mod registration;
