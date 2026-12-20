use crate::interop::InteropBackend;
#[derive(Debug)]
pub enum BackendError {
    WrongBackend(InteropBackend),
    NoHalDevice,
    NullLayer,
    QueueAlloc,
    SharedEventAlloc,
    Poll(String),
    NoDrawable,
    CommandBufferAlloc,
    BlitEncoderAlloc,
    UnsupportedFormat(String),
    IOSurface(String),
    MtlTextureFromIOSurface(String),
    Unwired(&'static str),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongBackend(b) => {
                write!(f, "MacosCALayerBackend requires Metal, found {b:?}")
            },
            Self::NoHalDevice => {
                f.write_str("MacosCALayerBackend: wgpu-hal Metal device unavailable")
            },
            Self::NullLayer => f.write_str("MacosCALayerBackend: null root-layer pointer"),
            Self::QueueAlloc => f.write_str("MacosCALayerBackend: newCommandQueue returned nil"),
            Self::SharedEventAlloc => {
                f.write_str("MacosCALayerBackend: newSharedEvent returned nil")
            },
            Self::Poll(err) => write!(f, "MacosCALayerBackend: wgpu device.poll: {err}"),
            Self::NoDrawable => f.write_str("MacosCALayerBackend: nextDrawable returned nil"),
            Self::CommandBufferAlloc => {
                f.write_str("MacosCALayerBackend: commandBuffer returned nil")
            },
            Self::BlitEncoderAlloc => {
                f.write_str("MacosCALayerBackend: blitCommandEncoder returned nil")
            },
            Self::UnsupportedFormat(fmt) => {
                write!(
                    f,
                    "MacosCALayerBackend: unsupported destination format: {fmt}"
                )
            },
            Self::IOSurface(reason) => {
                write!(
                    f,
                    "MacosCALayerBackend: IOSurface creation failed: {reason}"
                )
            },
            Self::MtlTextureFromIOSurface(reason) => write!(
                f,
                "MacosCALayerBackend: MTLDevice::newTextureWithDescriptor:iosurface:plane: failed: {reason}",
            ),
            Self::Unwired(area) => write!(f, "MacosCALayerBackend: not yet wired: {area}"),
        }
    }
}

impl std::error::Error for BackendError {}
