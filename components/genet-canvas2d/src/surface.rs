// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The raster target a context draws into, and the policy choosing it.

use netrender::vello_backends::surface::{CpuSurface, SurfaceBatch, SurfaceError, SurfaceReport};

/// A persistent premultiplied RGBA8 target. The CPU surface is the
/// reference; a GPU surface implements the same contract.
pub trait CanvasSurface: Send {
    fn size(&self) -> (u32, u32);
    /// Bumped by every change to the pixels.
    fn generation(&self) -> u64;
    /// Draw a batch onto the existing pixels.
    ///
    /// # Errors
    /// When the batch is malformed or cannot be drawn; nothing is drawn.
    fn apply(&mut self, batch: &SurfaceBatch) -> Result<SurfaceReport, SurfaceError>;
    /// Premultiplied pixels of `[x, y, w, h]`.
    ///
    /// # Errors
    /// `Region` when the rectangle leaves the surface or `out` is the wrong length.
    fn read(&self, region: [u32; 4], out: &mut [u8]) -> Result<(), SurfaceError>;
    /// Replace premultiplied pixels of `[x, y, w, h]` without compositing.
    ///
    /// # Errors
    /// `Region` as for `read`, `NotPremultiplied` for invalid pixels.
    fn write(&mut self, region: [u32; 4], pixels: &[u8]) -> Result<(), SurfaceError>;
    fn clear(&mut self);
    /// The external texture a GPU-backed surface paints through; `None` for
    /// a surface whose pixels paint as an image.
    fn texture_key(&self) -> Option<u64> {
        None
    }
    /// A CPU copy of the pixels, for a GPU-backed surface. This waits for
    /// the GPU, so only a demotion calls it.
    fn download(&self) -> Option<CpuSurface> {
        None
    }
    /// Whether the device holding the pixels was lost.
    fn lost(&self) -> bool {
        false
    }
}

impl CanvasSurface for CpuSurface {
    fn size(&self) -> (u32, u32) {
        (u32::from(self.width()), u32::from(self.height()))
    }

    fn generation(&self) -> u64 {
        CpuSurface::generation(self)
    }

    fn apply(&mut self, batch: &SurfaceBatch) -> Result<SurfaceReport, SurfaceError> {
        CpuSurface::apply(self, batch)
    }

    fn read(&self, region: [u32; 4], out: &mut [u8]) -> Result<(), SurfaceError> {
        CpuSurface::read(self, region, out)
    }

    fn write(&mut self, region: [u32; 4], pixels: &[u8]) -> Result<(), SurfaceError> {
        CpuSurface::write(self, region, pixels)
    }

    fn clear(&mut self) {
        CpuSurface::clear(self);
    }
}

/// Which surface a new canvas gets. `willReadFrequently`, worker realms
/// and `OffscreenCanvas` always get the CPU surface, and a canvas that
/// script reads back moves to it (R1, R11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasBackendPolicy {
    /// Always the CPU surface: the reference output.
    #[default]
    ForceCpu,
    /// A GPU surface when the host offers one, the CPU surface otherwise.
    PreferGpu,
}

/// Makes surfaces for a policy. The host supplies GPU surfaces.
pub trait SurfaceFactory: Send + Sync {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn CanvasSurface>>;
}

/// A surface of `width` x `height` under `policy`; `None` for a size no
/// surface can hold (zero or too large), which draws nothing.
pub fn make_surface(
    policy: CanvasBackendPolicy,
    factory: Option<&dyn SurfaceFactory>,
    width: u32,
    height: u32,
) -> Option<Box<dyn CanvasSurface>> {
    if policy == CanvasBackendPolicy::PreferGpu
        && let Some(surface) = factory.and_then(|f| f.gpu(width, height))
    {
        return Some(surface);
    }
    CpuSurface::new(width, height)
        .ok()
        .map(|s| Box::new(s) as Box<dyn CanvasSurface>)
}
