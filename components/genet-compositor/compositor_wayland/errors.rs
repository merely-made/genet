use crate::interop::InteropBackend;

#[derive(Debug)]
pub enum BackendError {
    WrongBackend(InteropBackend),
    NullDisplay,
    NullSurface,
    MissingGlobal(&'static str),
    NoCompatibleFormat,
    BuffersBusy,
    Dmabuf(String),
    Wayland(String),
    Unwired(&'static str),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongBackend(b) => {
                write!(f, "WaylandSubsurfaceBackend requires Vulkan, found {b:?}")
            },
            Self::NullDisplay => f.write_str("WaylandSubsurfaceBackend: null wl_display"),
            Self::NullSurface => f.write_str("WaylandSubsurfaceBackend: null wl_surface"),
            Self::MissingGlobal(g) => {
                write!(f, "WaylandSubsurfaceBackend: missing Wayland global: {g}")
            },
            Self::NoCompatibleFormat => f.write_str(
                "WaylandSubsurfaceBackend: no (DRM format, modifier) pair supported by both \
                 the Vulkan device and the Wayland compositor",
            ),
            Self::BuffersBusy => f.write_str("Wayland presentation buffers in use"),
            Self::Dmabuf(m) => write!(f, "WaylandSubsurfaceBackend: dmabuf setup failed: {m}"),
            Self::Wayland(m) => write!(f, "WaylandSubsurfaceBackend: wayland call failed: {m}"),
            Self::Unwired(area) => {
                write!(f, "WaylandSubsurfaceBackend: not yet wired: {area}")
            },
        }
    }
}

impl std::error::Error for BackendError {}

impl BackendError {
    pub(super) fn into_presentation_error(self) -> crate::compositor::BoxedBackendError {
        match self {
            Self::BuffersBusy => Box::new(crate::compositor::PresentationPending),
            other => Box::new(other),
        }
    }
}
