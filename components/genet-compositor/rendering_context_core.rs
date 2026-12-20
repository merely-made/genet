#![deny(unsafe_code)]


use dpi::PhysicalSize;
use euclid::Size2D;
use image::RgbaImage;
use paint_types::units::{DeviceIntRect, DevicePixel};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

#[derive(Debug, Clone, Copy)]
pub struct WindowHandles {
    pub window: RawWindowHandle,
    pub display: RawDisplayHandle,
}

pub trait RenderingContextCore {

    fn size(&self) -> PhysicalSize<u32>;

    fn size2d(&self) -> Size2D<u32, DevicePixel> {
        let s = self.size();
        Size2D::new(s.width, s.height)
    }

    fn resize(&self, size: PhysicalSize<u32>);

    fn present(&self);

    fn read_to_image(&self, rect: DeviceIntRect) -> Option<RgbaImage>;

    fn window_handles(&self) -> Option<WindowHandles> {
        None
    }


    fn wgpu(&self) -> Option<&dyn WgpuCapability> {
        None
    }
}

pub trait WgpuCapability {
    fn instance(&self) -> wgpu::Instance;

    fn adapter(&self) -> wgpu::Adapter;

    fn device(&self) -> wgpu::Device;

    fn queue(&self) -> wgpu::Queue;

    fn acquire_frame_target(&self) -> Option<wgpu::TextureView>;

    fn hal_device_factory(
        &self,
    ) -> Option<Box<dyn FnOnce() -> (wgpu::Device, wgpu::Queue) + Send>> {
        None
    }
}
