#![deny(unsafe_op_in_unsafe_fn)]

use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InteropBackend {
    Vulkan,
    Metal,
    Dx12,
    Unknown,
}

pub fn detect_backend(device: &wgpu::Device) -> InteropBackend {
    unsafe {
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
        if device.as_hal::<wgpu::wgc::api::Vulkan>().is_some() {
            return InteropBackend::Vulkan;
        }

        #[cfg(target_vendor = "apple")]
        if device.as_hal::<wgpu::wgc::api::Metal>().is_some() {
            return InteropBackend::Metal;
        }

        #[cfg(target_os = "windows")]
        if device.as_hal::<wgpu::wgc::api::Dx12>().is_some() {
            return InteropBackend::Dx12;
        }
    }

    InteropBackend::Unknown
}

#[derive(Clone, Debug)]
pub struct HostWgpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub backend: InteropBackend,
}

impl HostWgpuContext {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            backend: detect_backend(&device),
            device,
            queue,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SyncMechanism {
    None,
    ExplicitExternalSemaphore,
    ExplicitFence,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum InteropError {
    BackendMismatch {
        expected: &'static str,
        actual: &'static str,
    },
    Dx12(String),
    Vulkan(String),
    Metal(String),
    UnsupportedSynchronization(SyncMechanism),
}

impl fmt::Display for InteropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendMismatch { expected, actual } => {
                write!(f, "backend mismatch: expected {expected}, found {actual}")
            },
            Self::Dx12(msg) => write!(f, "D3D12 interop failed: {msg}"),
            Self::Vulkan(msg) => write!(f, "Vulkan interop failed: {msg}"),
            Self::Metal(msg) => write!(f, "Metal interop failed: {msg}"),
            Self::UnsupportedSynchronization(m) => {
                write!(f, "unsupported synchronization mechanism: {m:?}")
            },
        }
    }
}

impl std::error::Error for InteropError {}

#[cfg(target_os = "windows")]
mod windows_dx12;

#[cfg(target_os = "windows")]
pub use windows_dx12::Dx12FenceSynchronizer;

#[cfg(target_os = "linux")]
mod vulkan_timeline;

#[cfg(target_os = "linux")]
pub use vulkan_timeline::VulkanTimelineSemaphoreSynchronizer;
