#![allow(unsafe_code)]
#![allow(dead_code)]

mod bake;
mod dmabuf;
mod errors;
mod wayland;

pub use errors::BackendError;

use std::ffi::c_void;
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};

use rustc_hash::FxHashMap;
use wgpu::Texture;

use crate::compositor::OsCompositorBackend;
use crate::interop::{HostWgpuContext, InteropBackend, SyncMechanism};
use netrender_device::compositor::SurfaceKey;

use bake::BakePipeline;
use dmabuf::{ChosenModifier, ExportableImage, ModifierTable, SurfaceBufferPool};
use wayland::WaylandState;

use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;

use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

pub struct WaylandSubsurfaceBackend {
    surfaces: FxHashMap<SurfaceKey, WaylandSurface>,

    master_side: Option<SurfaceBufferPool>,

    bake_pipeline: BakePipeline,
    modifier_table: ModifierTable,
    chosen: ChosenModifier,

    next_surface_id: u64,

    host: HostWgpuContext,
    wayland: WaylandState,
}

struct WaylandSurface {
    swap_pool: SurfaceBufferPool,
    bake: Option<SurfaceBufferPool>,

    viewport: WpViewport,
    alpha_modifier: Option<WpAlphaModifierSurfaceV1>,
    surface_id: u64,
    size: (u32, u32),

    dest_texture: wgpu::Texture,

    wl_subsurface: WlSubsurface,
    wl_surface: WlSurface,
}

unsafe impl Send for WaylandSubsurfaceBackend {}

impl WaylandSubsurfaceBackend {
    pub unsafe fn new(
        host: &HostWgpuContext,
        display: *mut c_void,
        parent_surface: *mut c_void,
    ) -> Result<Self, BackendError> {
        if host.backend != InteropBackend::Vulkan {
            return Err(BackendError::WrongBackend(host.backend));
        }

        let wayland = unsafe { WaylandState::new(display, parent_surface)? };
        let modifier_table = ModifierTable::new(host, wayland.advertised.clone())?;
        let chosen = modifier_table.choose()?;
        log::info!(
            "[WaylandSubsurfaceBackend] dmabuf modifier: format=0x{:08X} modifier=0x{:016X}",
            chosen.drm_format,
            chosen.drm_modifier,
        );

        let bake_pipeline = BakePipeline::new(&host.device);

        Ok(Self {
            surfaces: FxHashMap::default(),
            master_side: None,
            bake_pipeline,
            modifier_table,
            chosen,
            next_surface_id: 0,
            host: host.clone(),
            wayland,
        })
    }
}

impl WaylandSubsurfaceBackend {
    fn allocate_pool(
        &mut self,
        surface_id: u64,
        width: u32,
        height: u32,
    ) -> Result<SurfaceBufferPool, BackendError> {
        let chosen = self.chosen;
        let slot0 = self.build_slot(surface_id, 0, width, height, chosen)?;
        let slot1 = self.build_slot(surface_id, 1, width, height, chosen)?;
        Ok(SurfaceBufferPool {
            width,
            height,
            chosen,
            slots: [slot0, slot1],
        })
    }

    fn build_slot(
        &self,
        surface_id: u64,
        slot_index: u8,
        width: u32,
        height: u32,
        chosen: ChosenModifier,
    ) -> Result<dmabuf::BufferSlot, BackendError> {
        let image = ExportableImage::new(&self.host, width, height, chosen.drm_modifier)?;
        let in_flight = Arc::new(Mutex::new(false));
        let user_data = dmabuf::BufferSlotUserData {
            surface_id,
            slot_index,
            in_flight: in_flight.clone(),
        };

        let params: ZwpLinuxBufferParamsV1 = self
            .wayland
            .globals
            .dmabuf
            .create_params(&self.wayland.queue_handle, ());
        let plane = image.planes[0];
        let dup_fd = image
            .dmabuf_fd
            .try_clone()
            .map_err(|e| BackendError::Dmabuf(format!("dup fd: {e}")))?;
        params.add(
            dup_fd.as_fd(),
            0,
            plane.offset as u32,
            plane.pitch as u32,
            (chosen.drm_modifier >> 32) as u32,
            chosen.drm_modifier as u32,
        );
        let wl_buffer = params.create_immed(
            width as i32,
            height as i32,
            chosen.drm_format,
            wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::Flags::empty(),
            &self.wayland.queue_handle,
            user_data,
        );

        Ok(dmabuf::BufferSlot {
            image,
            wl_buffer,
            in_flight,
        })
    }

    pub fn present_master(&mut self, master: &Texture) -> Result<(), BackendError> {
        self.wayland.dispatch_pending()?;

        let size = master.size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }

        let need_realloc = match &self.master_side {
            Some(p) => p.width != size.width || p.height != size.height,
            None => true,
        };
        if need_realloc {
            self.master_side = Some(self.allocate_pool(0, size.width, size.height)?);
        }
        let pool = self.master_side.as_mut().expect("just allocated");

        let slot_index = pool.acquire().ok_or(BackendError::BuffersBusy)?;
        let slot = &pool.slots[slot_index];

        let mut encoder =
            self.host
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("WaylandSubsurfaceBackend::present_master master→side"),
                });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: master,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &slot.image.wgpu_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
        );
        self.host.queue.submit([encoder.finish()]);

        self.wayland
            .parent_surface
            .attach(Some(&slot.wl_buffer), 0, 0);
        self.wayland
            .parent_surface
            .damage_buffer(0, 0, size.width as i32, size.height as i32);
        self.wayland.parent_surface.commit();
        self.wayland.flush()?;

        Ok(())
    }

    fn declare_inherent(
        &mut self,
        key: SurfaceKey,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture, BackendError> {
        if format != wgpu::TextureFormat::Rgba8Unorm {
            return Err(BackendError::Dmabuf(format!(
                "declare: unsupported format {format:?} (only Rgba8Unorm)"
            )));
        }

        self.next_surface_id += 1;
        let surface_id = self.next_surface_id;

        let dest_texture = self.host.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WaylandSubsurfaceBackend dest"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let swap_pool = self.allocate_pool(surface_id, width, height)?;

        let wl_surface = self
            .wayland
            .globals
            .compositor
            .create_surface(&self.wayland.queue_handle, ());
        let wl_subsurface = self.wayland.globals.subcompositor.get_subsurface(
            &wl_surface,
            &self.wayland.parent_surface,
            &self.wayland.queue_handle,
            (),
        );
        wl_subsurface.set_desync();
        wl_subsurface.set_position(0, 0);

        let viewport = self.wayland.globals.viewporter.get_viewport(
            &wl_surface,
            &self.wayland.queue_handle,
            (),
        );
        let alpha_modifier = self
            .wayland
            .globals
            .alpha_modifier
            .as_ref()
            .map(|am| am.get_surface(&wl_surface, &self.wayland.queue_handle, ()));

        self.surfaces.insert(
            key,
            WaylandSurface {
                swap_pool,
                bake: None,
                viewport,
                alpha_modifier,
                surface_id,
                size: (width, height),
                dest_texture: dest_texture.clone(),
                wl_subsurface,
                wl_surface,
            },
        );

        Ok(dest_texture)
    }

    fn present_inherent(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), BackendError> {
        self.wayland.dispatch_pending()?;

        let needs_rotation = transform[1].abs() > 1e-6 || transform[2].abs() > 1e-6;
        let needs_alpha_bake =
            !self.wayland.globals.alpha_modifier.is_some() && (opacity - 1.0).abs() > 1e-6;

        if needs_rotation || needs_alpha_bake {
            return self.present_baked_path(key, transform, clip, opacity);
        }

        let surface = self.surfaces.get_mut(&key).ok_or_else(|| {
            BackendError::Wayland(format!("present({key:?}): surface not declared"))
        })?;

        let slot_index = surface
            .swap_pool
            .acquire()
            .ok_or(BackendError::BuffersBusy)?;
        let slot = &surface.swap_pool.slots[slot_index];

        let mut encoder =
            self.host
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("WaylandSubsurfaceBackend::present dest→slot"),
                });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &surface.dest_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &slot.image.wgpu_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: surface.size.0,
                height: surface.size.1,
                depth_or_array_layers: 1,
            },
        );
        self.host.queue.submit([encoder.finish()]);

        let m11 = transform[0];
        let m22 = transform[3];
        let dest_w = (surface.size.0 as f32 * m11).round().max(1.0) as i32;
        let dest_h = (surface.size.1 as f32 * m22).round().max(1.0) as i32;
        surface
            .viewport
            .set_source(0.0, 0.0, surface.size.0 as f64, surface.size.1 as f64);
        surface.viewport.set_destination(dest_w, dest_h);

        let tx = transform[4].round() as i32;
        let ty = transform[5].round() as i32;
        surface.wl_subsurface.set_position(tx, ty);

        match clip {
            Some([x0, y0, x1, y1]) => {
                let region = self
                    .wayland
                    .globals
                    .compositor
                    .create_region(&self.wayland.queue_handle, ());
                region.add(
                    x0.round() as i32,
                    y0.round() as i32,
                    (x1 - x0).round().max(0.0) as i32,
                    (y1 - y0).round().max(0.0) as i32,
                );
                surface.wl_surface.set_input_region(Some(&region));
                region.destroy();
            },
            None => {
                surface.wl_surface.set_input_region(None);
            },
        }

        if let Some(am) = &surface.alpha_modifier {
            let multiplier = (opacity.clamp(0.0, 1.0) * (u32::MAX as f32)).round() as u32;
            am.set_multiplier(multiplier);
        }

        surface.wl_surface.attach(Some(&slot.wl_buffer), 0, 0);
        surface
            .wl_surface
            .damage_buffer(0, 0, surface.size.0 as i32, surface.size.1 as i32);
        surface.wl_surface.commit();
        self.wayland.flush()?;

        Ok(())
    }

    fn present_baked_path(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), BackendError> {
        let (surface_id, need_realloc, bbox_w, bbox_h, min_x, min_y) = {
            let surface = self.surfaces.get(&key).ok_or_else(|| {
                BackendError::Wayland(format!("present({key:?}): surface not declared"))
            })?;
            let (src_w, src_h) = surface.size;

            let corners = [
                (0.0_f32, 0.0_f32),
                (src_w as f32, 0.0),
                (0.0, src_h as f32),
                (src_w as f32, src_h as f32),
            ];
            let mapped: Vec<(f32, f32)> = corners
                .iter()
                .map(|(x, y)| {
                    (
                        transform[0] * x + transform[2] * y,
                        transform[1] * x + transform[3] * y,
                    )
                })
                .collect();
            let min_x = mapped.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
            let max_x = mapped.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
            let min_y = mapped.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
            let max_y = mapped.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
            let bbox_w = (max_x - min_x).ceil().max(1.0) as u32;
            let bbox_h = (max_y - min_y).ceil().max(1.0) as u32;

            let need_realloc = match &surface.bake {
                Some(p) => p.width != bbox_w || p.height != bbox_h,
                None => true,
            };
            (
                surface.surface_id,
                need_realloc,
                bbox_w,
                bbox_h,
                min_x,
                min_y,
            )
        };

        if need_realloc {
            let id = surface_id * 10 + 1;
            let new_pool = self.allocate_pool(id, bbox_w, bbox_h)?;
            let surface = self.surfaces.get_mut(&key).expect("re-borrowed");
            surface.bake = Some(new_pool);
        }

        let slot_index = self
            .surfaces
            .get_mut(&key)
            .expect("re-borrowed")
            .bake
            .as_mut()
            .expect("just allocated")
            .acquire()
            .ok_or(BackendError::BuffersBusy)?;

        let opacity_multiplier = if self.wayland.globals.alpha_modifier.is_some() {
            1.0
        } else {
            opacity
        };
        {
            let surface = self.surfaces.get(&key).expect("re-borrowed");
            let dst = &surface.bake.as_ref().expect("just allocated").slots[slot_index]
                .image
                .wgpu_texture;
            self.bake_pipeline.bake(
                &self.host.device,
                &self.host.queue,
                &surface.dest_texture,
                dst,
                [transform[0], transform[1], transform[2], transform[3]],
                opacity_multiplier,
            );
        }

        let surface = self.surfaces.get_mut(&key).expect("re-borrowed");

        surface
            .viewport
            .set_source(0.0, 0.0, bbox_w as f64, bbox_h as f64);
        surface
            .viewport
            .set_destination(bbox_w as i32, bbox_h as i32);

        let tx = (transform[4] + min_x).round() as i32;
        let ty = (transform[5] + min_y).round() as i32;
        surface.wl_subsurface.set_position(tx, ty);

        match clip {
            Some([x0, y0, x1, y1]) => {
                let region = self
                    .wayland
                    .globals
                    .compositor
                    .create_region(&self.wayland.queue_handle, ());
                region.add(
                    x0.round() as i32,
                    y0.round() as i32,
                    (x1 - x0).round().max(0.0) as i32,
                    (y1 - y0).round().max(0.0) as i32,
                );
                surface.wl_surface.set_input_region(Some(&region));
                region.destroy();
            },
            None => {
                surface.wl_surface.set_input_region(None);
            },
        }
        if let Some(am) = &surface.alpha_modifier {
            let multiplier = (opacity.clamp(0.0, 1.0) * (u32::MAX as f32)).round() as u32;
            am.set_multiplier(multiplier);
        }

        let slot_wl_buffer =
            &surface.bake.as_ref().expect("just allocated").slots[slot_index].wl_buffer;
        surface.wl_surface.attach(Some(slot_wl_buffer), 0, 0);
        surface
            .wl_surface
            .damage_buffer(0, 0, bbox_w as i32, bbox_h as i32);
        surface.wl_surface.commit();
        self.wayland.flush()?;

        Ok(())
    }
}

impl OsCompositorBackend for WaylandSubsurfaceBackend {
    fn interop_backend(&self) -> InteropBackend {
        InteropBackend::Vulkan
    }

    fn sync_mechanism(&self) -> SyncMechanism {
        SyncMechanism::None
    }

    fn present_master(
        &mut self,
        master: &Texture,
    ) -> Result<(), crate::compositor::BoxedBackendError> {
        WaylandSubsurfaceBackend::present_master(self, master)
            .map_err(BackendError::into_presentation_error)
    }

    fn declare(
        &mut self,
        key: SurfaceKey,
        host: &HostWgpuContext,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture, crate::compositor::BoxedBackendError> {
        let _ = host;
        WaylandSubsurfaceBackend::declare_inherent(self, key, width, height, format)
            .map_err(|e| Box::new(e) as crate::compositor::BoxedBackendError)
    }

    fn present(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), crate::compositor::BoxedBackendError> {
        WaylandSubsurfaceBackend::present_inherent(self, key, transform, clip, opacity)
            .map_err(BackendError::into_presentation_error)
    }

    fn destroy(&mut self, key: SurfaceKey) {
        if let Some(surface) = self.surfaces.remove(&key) {
            surface.wl_subsurface.destroy();
            surface.wl_surface.destroy();
            drop(surface);
        }
    }
}
