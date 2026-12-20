mod a11y;
pub use a11y::{A11yActionRequest, AccessKitBridge, BridgeStatus};

use std::sync::Arc;

use netrender::{ColorLoad, NetrenderOptions, Renderer, Scene};
use winit::event::MouseScrollDelta;
use winit::window::Window;

pub use genet_render_host::{RenderCore, WindowSurface};

pub struct SurfaceHost {
    core: Arc<RenderCore>,
    surface: WindowSurface,
}

impl SurfaceHost {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_shared_core(
        window: Arc<dyn Window>,
        width: u32,
        height: u32,
        core: Arc<RenderCore>,
    ) -> Result<Self, String> {
        let surface = core.create_surface(window, width, height)?;
        Ok(Self { core, surface })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn boot(
        window: Arc<dyn Window>,
        width: u32,
        height: u32,
        options: NetrenderOptions,
    ) -> Result<Self, String> {
        Self::boot_with_transparency(window, width, height, options, false)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn boot_with_transparency(
        window: Arc<dyn Window>,
        width: u32,
        height: u32,
        options: NetrenderOptions,
        transparent: bool,
    ) -> Result<Self, String> {
        let core = Arc::new(RenderCore::boot(options)?);
        let surface = core.create_surface_with_transparency(window, width, height, transparent)?;
        Ok(Self { core, surface })
    }

    pub async fn boot_async(
        window: Arc<dyn Window>,
        width: u32,
        height: u32,
        options: NetrenderOptions,
    ) -> Result<Self, String> {
        let core = Arc::new(RenderCore::boot_async(options).await?);
        let surface = core.create_surface(window, width, height)?;
        Ok(Self { core, surface })
    }

    pub fn core(&self) -> &RenderCore {
        self.core.as_ref()
    }

    pub fn shared_core(&self) -> Arc<RenderCore> {
        Arc::clone(&self.core)
    }

    pub fn renderer(&self) -> &Renderer {
        self.core.renderer()
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.surface.format()
    }

    pub fn device(&self) -> &wgpu::Device {
        self.core.device()
    }

    pub fn queue(&self) -> &wgpu::Queue {
        self.core.queue()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface.resize(&self.core, width, height);
    }

    pub fn rasterize(
        &self,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        self.core.rasterize(scene, w, h, clear)
    }

    pub fn rasterize_scaled(
        &self,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        self.core.rasterize_scaled(scene, w, h, clear, scale)
    }

    pub fn rasterize_scaled_with_external_textures(
        &self,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
        external_textures: &[netrender::ExternalTextureComposite<'_>],
    ) -> (wgpu::Texture, wgpu::TextureView) {
        self.core.rasterize_scaled_with_external_textures(
            scene,
            w,
            h,
            clear,
            scale,
            external_textures,
        )
    }

    pub fn acquire(&self) -> Option<wgpu::SurfaceTexture> {
        self.surface.acquire(&self.core)
    }

    pub fn acquire_status(&self) -> genet_render_host::SurfaceAcquire {
        self.surface.acquire_status(&self.core)
    }
}

pub const WHEEL_LINE_PX: f32 = 48.0;

pub fn wheel_delta_from_winit(delta: MouseScrollDelta) -> (f32, f32) {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => (-x * WHEEL_LINE_PX, -y * WHEEL_LINE_PX),
        MouseScrollDelta::PixelDelta(p) => (-(p.x as f32), -(p.y as f32)),
        _ => (0.0, 0.0),
    }
}

pub fn wheel_delta_from_winit_logical(delta: MouseScrollDelta, scale_factor: f64) -> (f32, f32) {
    match delta {
        MouseScrollDelta::LineDelta(..) => wheel_delta_from_winit(delta),
        MouseScrollDelta::PixelDelta(p) => {
            let scale = if scale_factor > 0.0 {
                scale_factor
            } else {
                1.0
            };
            ((-(p.x / scale)) as f32, (-(p.y / scale)) as f32)
        },
        _ => (0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use winit::dpi::PhysicalPosition;

    use super::*;

    #[test]
    fn wheel_line_delta_maps_to_document_scroll() {
        let (dx, down) = wheel_delta_from_winit(MouseScrollDelta::LineDelta(0.0, -1.0));
        assert_eq!(dx, 0.0);
        assert!(
            (down - WHEEL_LINE_PX).abs() < 0.01,
            "one line down = +{WHEEL_LINE_PX}px, got {down}"
        );
        let (_, up) = wheel_delta_from_winit(MouseScrollDelta::LineDelta(0.0, 1.0));
        assert!(
            (up + WHEEL_LINE_PX).abs() < 0.01,
            "one line up = -{WHEEL_LINE_PX}px, got {up}"
        );
    }

    #[test]
    fn wheel_pixel_delta_passes_through() {
        let got = wheel_delta_from_winit(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            3.0, -10.0,
        )));
        assert_eq!(got, (-3.0, 10.0));
    }

    #[test]
    fn wheel_pixel_delta_scales_to_logical_pixels() {
        let physical = MouseScrollDelta::PixelDelta(PhysicalPosition::new(3.0, -10.0));
        assert_eq!(
            wheel_delta_from_winit_logical(physical, 1.0),
            wheel_delta_from_winit(physical),
            "scale 1 must agree with the device-px mapping"
        );
        assert_eq!(
            wheel_delta_from_winit_logical(physical, 2.0),
            (-1.5, 5.0),
            "scale 2 halves the distance"
        );
        assert_eq!(
            wheel_delta_from_winit_logical(physical, 0.0),
            (-3.0, 10.0),
            "a non-positive scale factor reads as 1.0"
        );
    }

    #[test]
    fn wheel_line_delta_is_scale_independent() {
        let lines = MouseScrollDelta::LineDelta(0.0, -1.0);
        assert_eq!(
            wheel_delta_from_winit_logical(lines, 2.0),
            wheel_delta_from_winit(lines)
        );
        assert_eq!(
            wheel_delta_from_winit_logical(lines, 2.0),
            (0.0, WHEEL_LINE_PX)
        );
    }
}
