#![deny(unsafe_code)]

#[allow(unsafe_code)]
pub mod interop;
pub mod rendering_context_core;

pub use crate::compositor::{
    OsCompositorBackend, PaintCompositor, PresentationOutcome, PresentationPending, PresentationRoute,
    PresentationStage, ServoCompositor, WgpuMasterCaptureBackend,
};
#[cfg(target_vendor = "apple")]
pub use crate::compositor_calayer::{
    BackendError as MacosCALayerBackendError, MacosCALayerBackend,
};
#[cfg(target_os = "macos")]
pub use crate::compositor_calayer::{MacosImportedPane, OpaquePaneDrag};
#[cfg(target_os = "windows")]
pub use crate::compositor_dxgi::{BackendError as WindowsDxgiBackendError, WindowsDxgiBackend};
pub use crate::compositor_factory::{
    BoxedFactoryError, CompositorSelection, default_compositor_for_window,
    default_compositor_for_window_or_capture,
};
#[cfg(target_os = "linux")]
pub use crate::compositor_wayland::{
    BackendError as WaylandSubsurfaceBackendError, WaylandSubsurfaceBackend,
};
#[cfg(target_os = "windows")]
pub use crate::interop::Dx12FenceSynchronizer;
pub use crate::interop::{HostWgpuContext, InteropBackend, InteropError, SyncMechanism};

mod compositor;
#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
mod compositor_calayer;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod compositor_dxgi;
mod compositor_factory;
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod compositor_wayland;
