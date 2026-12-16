// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

const TYPE: u32 = 0x8cd0;
const NAME: u32 = 0x8cd1;
const ENCODING: u32 = 0x8210;
const COMPONENT_TYPE: u32 = 0x8211;
const LINEAR: u32 = 0x2601;
const SRGB: u32 = 0x8c40;
const UNSIGNED_NORMALIZED: u32 = 0x8c17;

impl WebGlContext {
    pub(super) fn attachment_parameter(
        &self,
        framebuffer: Option<WebGlFramebufferId>,
        attachment: u32,
        pname: u32,
    ) -> Result<Reply, WebGlError> {
        let Some(framebuffer) = framebuffer else {
            return self.default_attachment_parameter(attachment, pname);
        };
        let fbo = self
            .framebuffers
            .get(&framebuffer)
            .ok_or(WebGlError::InvalidOperation)?;
        let image = match attachment {
            _ if let Some(index) = self.color_attachment_index(attachment) => fbo.color(index),
            DEPTH_ATTACHMENT => fbo.depth,
            STENCIL_ATTACHMENT => fbo.stencil,
            DEPTH_STENCIL_ATTACHMENT if self.profile == Profile::WebGl1 => fbo.combined,
            DEPTH_STENCIL_ATTACHMENT if fbo.depth == fbo.stencil => fbo.depth,
            // Object queries compare names even when different layers of that
            // object make the framebuffer unsupported for rendering.
            DEPTH_STENCIL_ATTACHMENT if matches!(pname, NAME | TYPE) => {
                match (fbo.depth, fbo.stencil) {
                    (Some(FramebufferAttachment::Texture(d)), Some(FramebufferAttachment::Texture(s)))
                        if d.id == s.id => fbo.depth,
                    _ => return Err(WebGlError::InvalidOperation),
                }
            },
            DEPTH_STENCIL_ATTACHMENT => return Err(WebGlError::InvalidOperation),
            _ => return Err(WebGlError::InvalidEnum),
        };
        let Some(image) = image else {
            return match (pname, self.profile) {
                (TYPE, _) => Ok(Reply::Int(0)),
                (NAME, Profile::WebGl2) => Ok(Reply::Null),
                (_, Profile::WebGl2) => Err(WebGlError::InvalidOperation),
                _ => Err(WebGlError::InvalidEnum),
            };
        };
        let (kind, name, texture) = match image {
            FramebufferAttachment::Texture(texture) => (0x1702, texture.id.0, Some(texture)),
            FramebufferAttachment::Renderbuffer(id) => (renderbuffers::RENDERBUFFER, id.0, None),
        };
        match pname {
            TYPE => Ok(Reply::Int(i64::from(kind))),
            NAME => Ok(Reply::Object(ObjectId(name))),
            0x8cd2 => texture
                .map(|t| Reply::Int(i64::from(t.level)))
                .ok_or(WebGlError::InvalidEnum),
            0x8cd3 => texture
                .map(|t| {
                    Reply::Int(if t.kind == TextureKind::TextureCube {
                        i64::from(0x8515 + t.layer)
                    } else {
                        0
                    })
                })
                .ok_or(WebGlError::InvalidEnum),
            0x8cd4 if self.profile == Profile::WebGl2 => texture
                .map(|t| {
                    Reply::Int(i64::from(
                        if matches!(t.kind, TextureKind::Texture3D | TextureKind::Texture2DArray) {
                            t.layer
                        } else {
                            0
                        },
                    ))
                })
                .ok_or(WebGlError::InvalidEnum),
            ENCODING | COMPONENT_TYPE | 0x8212..=0x8217
                if self.profile == Profile::WebGl2
                    || (pname == COMPONENT_TYPE && self.has_float_color()) =>
            {
                let (format, bits) = match image {
                    FramebufferAttachment::Texture(t) => self
                        .texture_attachment(t)
                        .map(|image| (image.texture.format(), image.color_bits())),
                    FramebufferAttachment::Renderbuffer(id) => self
                        .renderbuffer_image(id)
                        .map(|image| (image.format.storage, image.format.bits)),
                }
                .ok_or(WebGlError::InvalidOperation)?;
                if pname == COMPONENT_TYPE && attachment == DEPTH_STENCIL_ATTACHMENT {
                    return Err(WebGlError::InvalidOperation);
                }
                if pname == COMPONENT_TYPE && attachment == STENCIL_ATTACHMENT && bits[5] != 0 {
                    return Ok(Reply::Int(0x1405));
                }
                attachment_scalar(pname, format, bits)
            },
            _ => Err(WebGlError::InvalidEnum),
        }
    }

    fn default_attachment_parameter(
        &self,
        attachment: u32,
        pname: u32,
    ) -> Result<Reply, WebGlError> {
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        let (format, bits, present) = match attachment {
            0x0405 => (
                self.canvas.descriptor.format,
                [8, 8, 8, 8 * u8::from(self.context_options.alpha), 0, 0],
                true,
            ),
            0x1801 => (
                self.canvas
                    .depth_format()
                    .unwrap_or(wgpu::TextureFormat::Depth24Plus),
                [0, 0, 0, 0, self.default_depth_bits(), 0],
                self.canvas.has_depth(),
            ),
            0x1802 => (
                wgpu::TextureFormat::Stencil8,
                [0, 0, 0, 0, 0, 8],
                self.canvas.has_stencil(),
            ),
            _ => return Err(WebGlError::InvalidEnum),
        };
        match pname {
            TYPE => Ok(Reply::Int(if present { 0x8218 } else { 0 })),
            NAME if !present => Ok(Reply::Null),
            _ if !present || pname == NAME => Err(WebGlError::InvalidOperation),
            _ => attachment_scalar(pname, format, bits),
        }
    }

    pub(in crate::webgl) fn current_color_bits(&mut self, channel: usize) -> u8 {
        let Some(id) = self.bound_framebuffer else {
            return if channel == 3 && !self.context_options.alpha { 0 } else { 8 };
        };
        if self.profile == Profile::WebGl2 {
            let result = {
                let mut active = (0..self.color_slot_limit())
                    .filter_map(|index| self.draw_color_attachment(index));
                let Some(first) = active.next() else {
                    return 0;
                };
                let bits = first.color_bits();
                if active.any(|attachment| attachment.texture.format() != first.texture.format()
                    || attachment.color_bits() != bits)
                {
                    None
                } else {
                    Some(bits[channel])
                }
            };
            return result.unwrap_or_else(|| {
                self.record_error(WebGlError::InvalidOperation);
                0
            });
        }
        match self.framebuffers.get(&id).and_then(|fbo| fbo.color(0)) {
            Some(FramebufferAttachment::Renderbuffer(id)) => self.renderbuffer_image(id)
                .map_or(0, |image| image.format.bits[channel]),
            Some(FramebufferAttachment::Texture(texture)) => self.texture_attachment(texture)
                .map_or(0, |image| image.color_bits()[channel]),
            None => 0,
        }
    }

    pub(in crate::webgl) fn depth_stencil_bits(&self, depth: bool) -> u8 {
        let Some(id) = self.bound_framebuffer else {
            return if depth {
                self.default_depth_bits()
            } else {
                8 * u8::from(self.canvas.has_stencil())
            };
        };
        let Some(fbo) = self.framebuffers.get(&id) else {
            return 0;
        };
        let attachment = if depth { fbo.depth } else { fbo.stencil }.or(fbo.combined);
        match attachment {
            Some(FramebufferAttachment::Renderbuffer(id)) => self
                .renderbuffer_image(id)
                .map_or(0, |image| image.format.bits[if depth { 4 } else { 5 }]),
            Some(FramebufferAttachment::Texture(texture)) => self
                .texture_attachment(texture)
                .and_then(|image| image.row)
                .map_or(0, |row| row.depth_stencil_bits()[usize::from(!depth)]),
            _ => 0,
        }
    }

    fn default_depth_bits(&self) -> u8 {
        if self.canvas.has_depth() { 24 } else { 0 }
    }
}

impl ColorAttachment<'_> {
    fn color_bits(&self) -> [u8; 6] {
        let mut bits = color_bits(self.texture.format());
        if let Some(row) = self.row.filter(|row| row.is_depth()) {
            bits[4..].copy_from_slice(&row.depth_stencil_bits());
        }
        if self.implicit_alpha {
            bits[3] = 0;
        }
        bits
    }
}

fn attachment_scalar(
    pname: u32,
    format: wgpu::TextureFormat,
    bits: [u8; 6],
) -> Result<Reply, WebGlError> {
    use wgpu::{TextureFormat as Format, TextureSampleType as Sample};
    let value = match pname {
        ENCODING => {
            if format.is_srgb() {
                SRGB
            } else {
                LINEAR
            }
        },
        COMPONENT_TYPE => match format {
            Format::Depth32Float
            | Format::Depth32FloatStencil8
            | Format::R16Float
            | Format::Rg16Float
            | Format::Rgba16Float
            | Format::R32Float
            | Format::Rg32Float
            | Format::Rgba32Float
            | Format::Rg11b10Ufloat => 0x1406,
            Format::Stencil8 => 0x1405,
            _ => match format.sample_type(None, None) {
                Some(Sample::Sint) => 0x1404,
                Some(Sample::Uint) => 0x1405,
                _ => UNSIGNED_NORMALIZED,
            },
        },
        0x8212..=0x8217 => u32::from(bits[(pname - 0x8212) as usize]),
        _ => return Err(WebGlError::InvalidEnum),
    };
    Ok(Reply::Int(i64::from(value)))
}

pub(in crate::webgl) fn color_bits(format: wgpu::TextureFormat) -> [u8; 6] {
    use wgpu::TextureFormat::*;
    let bits = match format {
        R8Unorm | Rg8Unorm | Rgba8Unorm | Rgba8UnormSrgb | R8Sint | Rg8Sint | Rgba8Sint
        | R8Uint | Rg8Uint | Rgba8Uint => 8,
        R16Float | Rg16Float | Rgba16Float | R16Sint | Rg16Sint | Rgba16Sint | R16Uint
        | Rg16Uint | Rgba16Uint => 16,
        R32Float | Rg32Float | Rgba32Float | R32Sint | Rg32Sint | Rgba32Sint | R32Uint
        | Rg32Uint | Rgba32Uint => 32,
        Rgb10a2Unorm | Rgb10a2Uint => return [10, 10, 10, 2, 0, 0],
        Rg11b10Ufloat => return [11, 11, 10, 0, 0, 0],
        _ => 0,
    };
    let mut output = [0; 6];
    output[..format.components() as usize].fill(bits);
    output
}
