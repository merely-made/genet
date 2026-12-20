use netrender::vello_backends::surface::{CpuSurface, SurfaceBatch, SurfaceError, SurfaceReport};

pub trait CanvasSurface: Send {
    fn size(&self) -> (u32, u32);
    fn generation(&self) -> u64;
    fn apply(&mut self, batch: &SurfaceBatch) -> Result<SurfaceReport, SurfaceError>;
    fn read(&self, region: [u32; 4], out: &mut [u8]) -> Result<(), SurfaceError>;
    fn write(&mut self, region: [u32; 4], pixels: &[u8]) -> Result<(), SurfaceError>;
    fn clear(&mut self);
    fn texture_key(&self) -> Option<u64> {
        None
    }
    fn download(&self) -> Option<CpuSurface> {
        None
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasBackendPolicy {
    #[default]
    ForceCpu,
    PreferGpu,
}

pub trait SurfaceFactory: Send + Sync {
    fn gpu(&self, width: u32, height: u32) -> Option<Box<dyn CanvasSurface>>;
}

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
