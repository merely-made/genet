// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{RenderbufferCommand, Reply};

pub(super) const RENDERBUFFER: u32 = 0x8d41;
const RGBA4: u32 = 0x8056;

#[derive(Default)]
pub(super) struct RenderbufferObject {
    pub(super) image: Option<RenderbufferImage>,
    was_bound: bool,
}

pub(super) struct RenderbufferImage {
    pub(super) size: (u32, u32),
    pub(super) format: RenderbufferFormat,
    pub(super) samples: u32,
    pub(super) backing: Option<(allocation::Texture, wgpu::TextureView)>,
}

#[derive(Clone, Copy)]
pub(super) struct RenderbufferFormat {
    pub(super) internal: u32,
    pub(super) storage: wgpu::TextureFormat,
    pub(super) bits: [u8; 6],
}

impl RenderbufferFormat {
    pub(super) fn has_color(self) -> bool {
        self.bits[..4].iter().any(|&bits| bits != 0)
    }

    pub(super) fn has_depth(self) -> bool {
        self.bits[4] != 0
    }

    pub(super) fn has_stencil(self) -> bool {
        self.bits[5] != 0
    }

    fn from_enum(internal: u32, context: &WebGlContext) -> Result<Self, WebGlError> {
        use wgpu::TextureFormat::*;
        // ES allows more precision than the legacy packed-color formats.
        // RGB storage backed by RGBA8 keeps its implicit alpha at one.
        let features = context.canvas.device.features();
        let (storage, bits) = match (internal, context.profile) {
            (internal, _) if context.float_color_enabled(internal) => {
                let row = formats::sized_format(internal).ok_or(WebGlError::InvalidEnum)?;
                (row.storage, framebuffers::color_bits(row.storage))
            },
            (RGBA4 | 0x8057, _) | (0x8058, Profile::WebGl2) => (Rgba8Unorm, [8, 8, 8, 8, 0, 0]),
            (0x8d62, _) | (0x8051, Profile::WebGl2) => (Rgba8Unorm, [8, 8, 8, 0, 0, 0]),
            (0x8229, Profile::WebGl2) => (R8Unorm, [8, 0, 0, 0, 0, 0]),
            (0x822b, Profile::WebGl2) => (Rg8Unorm, [8, 8, 0, 0, 0, 0]),
            (0x8059, Profile::WebGl2) => (Rgb10a2Unorm, [10, 10, 10, 2, 0, 0]),
            (0x8c43, Profile::WebGl2) => (Rgba8UnormSrgb, [8, 8, 8, 8, 0, 0]),
            (0x81a5, _) => (Depth16Unorm, [0, 0, 0, 0, 16, 0]),
            (0x81a6, Profile::WebGl2) => (Depth24Plus, [0, 0, 0, 0, 24, 0]),
            (0x8cac, Profile::WebGl2) => (Depth32Float, [0, 0, 0, 0, 32, 0]),
            (0x8d48, _) => (Stencil8, [0, 0, 0, 0, 0, 8]),
            (0x84f9, _) | (0x88f0, Profile::WebGl2) => (Depth24PlusStencil8, [0, 0, 0, 0, 24, 8]),
            (0x8cad, Profile::WebGl2) => (Depth32FloatStencil8, [0, 0, 0, 0, 32, 8]),
            (format, Profile::WebGl2) => {
                let row = formats::sized_format(format)
                    .filter(|row| row.renderable && matches!(row.storage.sample_type(None, None),
                        Some(wgpu::TextureSampleType::Sint | wgpu::TextureSampleType::Uint)))
                    .ok_or(WebGlError::InvalidEnum)?;
                (row.storage, framebuffers::color_bits(row.storage))
            },
            _ => return Err(WebGlError::InvalidEnum),
        };
        if !features.contains(storage.required_features()) {
            return Err(WebGlError::InvalidOperation);
        }
        Ok(Self {
            internal,
            storage,
            bits,
        })
    }
}

impl WebGlContext {
    pub(super) fn renderbuffer_command(
        &mut self,
        command: RenderbufferCommand,
    ) -> Result<Reply, WebGlError> {
        match command {
            RenderbufferCommand::Create => {
                Ok(Reply::Object(ObjectId(self.create_renderbuffer().0)))
            },
            RenderbufferCommand::Bind {
                target,
                renderbuffer,
            } => {
                validate_target(target)?;
                let id = self.optional_object(renderbuffer, ObjectKind::Renderbuffer)?;
                self.set_renderbuffer_binding(id.map(WebGlRenderbufferId))?;
                Ok(Reply::None)
            },
            RenderbufferCommand::Storage {
                target,
                internal_format,
                width,
                height,
            } => {
                validate_target(target)?;
                let format = RenderbufferFormat::from_enum(internal_format, self)?;
                self.allocate_renderbuffer(format, 0, width, height)?;
                Ok(Reply::None)
            },
            RenderbufferCommand::StorageMultisample {
                target,
                samples,
                internal_format,
                width,
                height,
            } => {
                self.require_multisample_api(target)?;
                let format = RenderbufferFormat::from_enum(internal_format, self)?;
                let samples = self.resolve_sample_request(format, samples)?;
                self.allocate_renderbuffer(format, samples, width, height)?;
                Ok(Reply::None)
            },
            RenderbufferCommand::InternalformatParameter {
                target,
                internal_format,
                pname,
            } => {
                self.require_multisample_api(target)?;
                if pname != multisample::SAMPLES || internal_format == 0x84f9 {
                    return Err(WebGlError::InvalidEnum);
                }
                let features = self.canvas.device.features();
                let format = RenderbufferFormat::from_enum(internal_format, self)?;
                Ok(Reply::UIntList(multisample::supported_samples(
                    format.storage,
                    features,
                )))
            },
            RenderbufferCommand::Parameter { target, pname } => {
                validate_target(target)?;
                Ok(Reply::Int(self.renderbuffer_parameter(pname)?))
            },
            command => self.renderbuffer_attachment_command(command),
        }
    }

    fn require_multisample_api(&self, target: u32) -> Result<(), WebGlError> {
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        validate_target(target)
    }

    fn resolve_sample_request(
        &self,
        format: RenderbufferFormat,
        requested: i32,
    ) -> Result<u32, WebGlError> {
        let requested = u32::try_from(requested).map_err(|_| WebGlError::InvalidValue)?;
        if requested == 0 {
            return Ok(0);
        }
        if format.internal == 0x84f9 {
            return Err(WebGlError::InvalidOperation);
        }
        multisample::supported_samples(format.storage, self.canvas.device.features())
            .into_iter()
            .rev()
            .find(|&count| count >= requested)
            .ok_or(WebGlError::InvalidOperation)
    }

    fn renderbuffer_parameter(&self, pname: u32) -> Result<i64, WebGlError> {
        let id = self
            .bound_renderbuffer
            .ok_or(WebGlError::InvalidOperation)?;
        let image = self
            .renderbuffers
            .get(&id)
            .and_then(|object| object.image.as_ref());
        let (size, format, bits) = image.map_or(((0, 0), RGBA4, [0; 6]), |image| {
            (image.size, image.format.internal, image.format.bits)
        });
        Ok(i64::from(match pname {
            0x8d42 => size.0,
            0x8d43 => size.1,
            0x8d44 => format,
            0x8d50..=0x8d55 => u32::from(bits[(pname - 0x8d50) as usize]),
            0x8cab if self.profile == Profile::WebGl2 => image.map_or(0, |image| image.samples),
            _ => return Err(WebGlError::InvalidEnum),
        }))
    }

    pub fn create_renderbuffer(&mut self) -> WebGlRenderbufferId {
        let id = WebGlRenderbufferId(self.allocate_object(ObjectKind::Renderbuffer).0);
        self.renderbuffers.insert(id, RenderbufferObject::default());
        id
    }

    pub fn bind_renderbuffer(&mut self, renderbuffer: Option<WebGlRenderbufferId>) {
        let result = if self.lost {
            Err(WebGlError::ContextLostWebgl)
        } else {
            self.set_renderbuffer_binding(renderbuffer)
        };
        if let Err(error) = result {
            self.record_error(error);
        }
    }

    fn set_renderbuffer_binding(
        &mut self,
        renderbuffer: Option<WebGlRenderbufferId>,
    ) -> Result<(), WebGlError> {
        if let Some(id) = renderbuffer {
            self.require_object(ObjectId(id.0), ObjectKind::Renderbuffer)?;
            self.renderbuffers.get_mut(&id).unwrap().was_bound = true;
        }
        self.bound_renderbuffer = renderbuffer;
        Ok(())
    }

    pub(super) fn is_renderbuffer(&self, id: ObjectId) -> bool {
        self.objects.get(&id) == Some(&ObjectKind::Renderbuffer)
            && self
                .renderbuffers
                .get(&WebGlRenderbufferId(id.0))
                .is_some_and(|object| object.was_bound)
    }

    pub fn renderbuffer_storage_rgba8(&mut self, width: u32, height: u32) {
        let format = RenderbufferFormat {
            internal: 0x8058,
            storage: wgpu::TextureFormat::Rgba8Unorm,
            bits: [8, 8, 8, 8, 0, 0],
        };
        let result = if self.lost {
            Err(WebGlError::ContextLostWebgl)
        } else if width == 0 || height == 0 {
            Err(WebGlError::InvalidValue)
        } else {
            self.allocate_renderbuffer(format, 0, width as i32, height as i32)
        };
        if let Err(error) = result {
            self.record_error(error);
        }
    }

    fn allocate_renderbuffer(
        &mut self,
        format: RenderbufferFormat,
        samples: u32,
        width: i32,
        height: i32,
    ) -> Result<(), WebGlError> {
        let max = self.canvas.device.limits().max_texture_dimension_2d as i32;
        if !(0..=max).contains(&width) || !(0..=max).contains(&height) {
            return Err(WebGlError::InvalidValue);
        }
        let id = self
            .bound_renderbuffer
            .ok_or(WebGlError::InvalidOperation)?;
        let size = (width as u32, height as u32);
        let backing = if width != 0 && height != 0 {
            Some(create_backing(
                &self.canvas.device,
                &self.canvas.queue,
                format,
                size,
                samples.max(1),
            )?)
        } else {
            None
        };
        self.renderbuffers
            .get_mut(&id)
            .ok_or(WebGlError::InvalidOperation)?
            .image = Some(RenderbufferImage {
            size,
            format,
            samples,
            backing,
        });
        self.finished = false;
        Ok(())
    }
}

pub(super) fn validate_target(target: u32) -> Result<(), WebGlError> {
    if target == RENDERBUFFER {
        Ok(())
    } else {
        Err(WebGlError::InvalidEnum)
    }
}

fn create_backing(
    device: &crate::WebGlDevice,
    queue: &wgpu::Queue,
    format: RenderbufferFormat,
    (width, height): (u32, u32),
    sample_count: u32,
) -> Result<(allocation::Texture, wgpu::TextureView), WebGlError> {
    use wgpu::TextureUsages as U;
    let usage = U::RENDER_ATTACHMENT
        | if format.has_color() && sample_count == 1 {
            U::COPY_SRC
        } else {
            U::empty()
        };
    let allowed = format
        .storage
        .guaranteed_format_features(device.features())
        .allowed_usages;
    if !allowed.contains(usage) {
        return Err(WebGlError::InvalidOperation);
    }
    let usage = usage | (allowed & U::TEXTURE_BINDING);
    let texture = allocation::texture(
        device,
        &wgpu::TextureDescriptor {
            label: Some("WebGL renderbuffer"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: format.storage,
            usage,
            view_formats: &[],
        },
    )?;
    let view = texture.create_view(&Default::default());
    initialize_backing(device, queue, &view, format);
    Ok((texture, view))
}

fn initialize_backing(
    device: &crate::WebGlDevice,
    queue: &wgpu::Queue,
    view: &wgpu::TextureView,
    format: RenderbufferFormat,
) {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Initialize WebGL renderbuffer"),
    });
    let colors = [format
        .has_color()
        .then_some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: clear_to(wgpu::Color {
                a: f64::from(format.bits[3] == 0),
                ..wgpu::Color::TRANSPARENT
            }),
        })];
    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Initialize WebGL renderbuffer"),
            color_attachments: &colors,
            depth_stencil_attachment: (!format.has_color()).then_some(
                wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: format.has_depth().then_some(clear_to(1.0)),
                    stencil_ops: format.has_stencil().then_some(clear_to(0)),
                },
            ),
            ..Default::default()
        });
    }
    queue.submit([encoder.finish()]);
}

pub(super) fn clear_to<T>(value: T) -> wgpu::Operations<T> {
    wgpu::Operations {
        load: wgpu::LoadOp::Clear(value),
        store: wgpu::StoreOp::Store,
    }
}
