#![allow(unsafe_code)]
#![allow(dead_code)]

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{MTLDevice, MTLDrawable, MTLPixelFormat, MTLTexture};
use objc2_quartz_core::{CAAutoresizingMask, CALayer, CAMetalDrawable, CAMetalLayer};
use rustc_hash::FxHashMap;
use wgpu::Texture;

use crate::compositor::OsCompositorBackend;
use crate::interop::{HostWgpuContext, InteropBackend, SyncMechanism};
use netrender_device::compositor::SurfaceKey;

mod errors;
mod iosurface;
#[cfg(target_os = "macos")]
mod pane_drag;
#[cfg(target_os = "macos")]
mod imported_pane;
#[cfg(target_os = "macos")]
pub use imported_pane::MacosImportedPane;
#[cfg(target_os = "macos")]
pub use pane_drag::OpaquePaneDrag;

pub use errors::BackendError;
use iosurface::{
    create_iosurface_rgba8, iosurface_to_mtl_texture, wgpu_texture_from_iosurface_mtl,
};

pub struct MacosCALayerBackend {
    wgpu_device: wgpu::Device,
    wgpu_queue: wgpu::Queue,
    master_to_drawable_blitter: wgpu::util::TextureBlitter,
    metal_device: Retained<ProtocolObject<dyn MTLDevice>>,
    metal_layer: Retained<CAMetalLayer>,
    parent_layer: Retained<CALayer>,
    surfaces: FxHashMap<SurfaceKey, CALayerSurface>,
}

struct CALayerSurface {
    layer: Retained<CALayer>,
    iosurface: CFRetained<IOSurfaceRef>,
    _mtl_texture: Retained<ProtocolObject<dyn MTLTexture>>,
    _destination_format: wgpu::TextureFormat,
}

unsafe impl Send for MacosCALayerBackend {}

impl MacosCALayerBackend {
    #[cfg(target_os = "macos")]
    pub fn begin_opaque_pane_drag(&self, key: SurfaceKey) -> Option<OpaquePaneDrag> {
        OpaquePaneDrag::begin(&self.surfaces.get(&key)?.layer)
    }

    pub unsafe fn new(
        host: &HostWgpuContext,
        root_layer: *mut std::ffi::c_void,
    ) -> Result<Self, BackendError> {
        if host.backend != InteropBackend::Metal {
            return Err(BackendError::WrongBackend(host.backend));
        }
        if root_layer.is_null() {
            return Err(BackendError::NullLayer);
        }

        let metal_device: Retained<ProtocolObject<dyn MTLDevice>> = unsafe {
            let hal_device = host
                .device
                .as_hal::<wgpu::wgc::api::Metal>()
                .ok_or(BackendError::NoHalDevice)?;
            let device = hal_device.raw_device().clone();
            drop(hal_device);
            device
        };

        let parent_layer: Retained<CALayer> = unsafe {
            Retained::retain(root_layer.cast::<CALayer>()).ok_or(BackendError::NullLayer)?
        };

        let metal_layer: Retained<CAMetalLayer> = {
            let layer = CAMetalLayer::new();
            layer.setDevice(Some(&*metal_device));
            layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            layer.setFramebufferOnly(false);
            layer.setFrame(parent_layer.bounds());
            layer.setAutoresizingMask(
                CAAutoresizingMask::LayerWidthSizable | CAAutoresizingMask::LayerHeightSizable,
            );
            layer.setContentsScale(parent_layer.contentsScale());
            layer
        };
        parent_layer.addSublayer(&metal_layer);

        let master_to_drawable_blitter =
            wgpu::util::TextureBlitter::new(&host.device, wgpu::TextureFormat::Bgra8Unorm);

        Ok(Self {
            wgpu_device: host.device.clone(),
            wgpu_queue: host.queue.clone(),
            master_to_drawable_blitter,
            metal_device,
            metal_layer,
            parent_layer,
            surfaces: FxHashMap::default(),
        })
    }

    pub fn present_master(&mut self, master: &Texture) -> Result<(), BackendError> {
        let size = master.size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }

        let target_size = CGSize {
            width: size.width as f64,
            height: size.height as f64,
        };
        if self.metal_layer.drawableSize() != target_size {
            self.metal_layer.setDrawableSize(target_size);
        }

        let drawable: Retained<ProtocolObject<dyn CAMetalDrawable>> = self
            .metal_layer
            .nextDrawable()
            .ok_or(BackendError::NoDrawable)?;
        let drawable_mtl_texture: Retained<ProtocolObject<dyn MTLTexture>> = drawable.texture();

        let drawable_wgpu = unsafe {
            let hal_texture = wgpu::hal::metal::Device::texture_from_raw(
                drawable_mtl_texture.clone(),
                wgpu::TextureFormat::Bgra8Unorm,
                objc2_metal::MTLTextureType::Type2D,
                1,
                1,
                wgpu::hal::CopyExtent {
                    width: size.width,
                    height: size.height,
                    depth: 1,
                },
                None,
            );
            self.wgpu_device
                .create_texture_from_hal::<wgpu::wgc::api::Metal>(
                    hal_texture,
                    &wgpu::TextureDescriptor {
                        label: Some("MacosCALayerBackend drawable view"),
                        size: wgpu::Extent3d {
                            width: size.width,
                            height: size.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    },
                    wgpu::TextureUses::UNINITIALIZED,
                )
        };
        let master_view = master.create_view(&wgpu::TextureViewDescriptor::default());
        let drawable_view = drawable_wgpu.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder =
            self.wgpu_device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("MacosCALayerBackend::present_master master->drawable"),
                });
        self.master_to_drawable_blitter.copy(
            &self.wgpu_device,
            &mut encoder,
            &master_view,
            &drawable_view,
        );
        self.wgpu_queue.submit([encoder.finish()]);

        let drawable_obj: &ProtocolObject<dyn objc2_metal::MTLDrawable> =
            ProtocolObject::from_ref(&*drawable);
        drawable_obj.present();

        Ok(())
    }
}

impl OsCompositorBackend for MacosCALayerBackend {
    fn interop_backend(&self) -> InteropBackend {
        InteropBackend::Metal
    }

    fn sync_mechanism(&self) -> SyncMechanism {
        SyncMechanism::None
    }

    fn present_master(
        &mut self,
        master: &Texture,
    ) -> Result<(), crate::compositor::BoxedBackendError> {
        MacosCALayerBackend::present_master(self, master)
            .map_err(|err| Box::new(err) as crate::compositor::BoxedBackendError)
    }

    fn declare(
        &mut self,
        key: SurfaceKey,
        host: &HostWgpuContext,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture, crate::compositor::BoxedBackendError> {
        if format != wgpu::TextureFormat::Rgba8Unorm {
            return Err(Box::new(BackendError::UnsupportedFormat(format!(
                "{format:?} (only Rgba8Unorm is supported today)"
            ))));
        }

        let iosurface = create_iosurface_rgba8(width, height)
            .map_err(|e| Box::new(BackendError::IOSurface(format!("{e}"))))?;

        let mtl_texture =
            iosurface_to_mtl_texture(&self.metal_device, &iosurface, width, height)
                .map_err(|e| Box::new(BackendError::MtlTextureFromIOSurface(format!("{e}"))))?;

        let dest =
            wgpu_texture_from_iosurface_mtl(host, mtl_texture.clone(), width, height, format);

        let layer = unsafe {
            let l = CALayer::new();
            l.setContentsScale(self.parent_layer.contentsScale());
            let iosurface_obj: *mut objc2::runtime::AnyObject =
                CFRetained::as_ptr(&iosurface).as_ptr() as *mut _;
            l.setContents(Some(&*iosurface_obj));
            l
        };

        layer.setFrame(CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: width as f64 / self.parent_layer.contentsScale(),
                height: height as f64 / self.parent_layer.contentsScale(),
            },
        });

        self.parent_layer.addSublayer(&layer);

        self.surfaces.insert(
            key,
            CALayerSurface {
                layer,
                iosurface,
                _mtl_texture: mtl_texture,
                _destination_format: format,
            },
        );

        Ok(dest)
    }

    fn destroy(&mut self, key: SurfaceKey) {
        if let Some(surface) = self.surfaces.remove(&key) {
            surface.layer.removeFromSuperlayer();
        }
    }

    fn present(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), crate::compositor::BoxedBackendError> {
        let Some(surface) = self.surfaces.get(&key) else {
            return Err(format!("present({key:?}) called before declare").into());
        };

        let scale = self.parent_layer.contentsScale();
        surface
            .layer
            .setAffineTransform(objc2_core_foundation::CGAffineTransform {
                a: transform[0] as f64,
                b: transform[1] as f64,
                c: transform[2] as f64,
                d: transform[3] as f64,
                tx: transform[4] as f64 / scale,
                ty: transform[5] as f64 / scale,
            });

        match clip {
            Some([x0, y0, x1, y1]) => {
                surface.layer.setMasksToBounds(true);
                surface.layer.setBounds(CGRect {
                    origin: CGPoint {
                        x: x0 as f64 / scale,
                        y: y0 as f64 / scale,
                    },
                    size: CGSize {
                        width: (x1 - x0) as f64 / scale,
                        height: (y1 - y0) as f64 / scale,
                    },
                });
            },
            None => {
                surface.layer.setMasksToBounds(false);
            },
        }

        surface.layer.setOpacity(opacity);
        Ok(())
    }
}
