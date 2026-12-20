pub const MAX_PIXELS: u64 = 16 * 1024 * 1024;

pub mod cmd;
pub mod color;
pub mod context;
pub mod filter;
pub mod font;
pub mod keywords;
pub mod lower;
pub mod paint;
pub mod path;
pub mod state;
pub mod surface;
pub mod text;

pub use color::Rgba;
pub use context::Context2d;
pub use context::pixels::CanvasFrame;
pub use paint::{CanvasGradient, CanvasPattern, GradientKind, Repetition};
pub use path::{CanvasPath, PathError};
pub use surface::{CanvasBackendPolicy, CanvasSurface, SurfaceFactory, make_surface};
pub use text::TextMetrics;

#[cfg(test)]
mod tests;
