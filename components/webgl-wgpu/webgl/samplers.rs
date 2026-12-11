// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::formats::FloatPrecision;
use super::*;
use webgl_api::Reply;
use webgl_essl::ast::{SamplerClass, SamplerDimension, SamplerType};
use webgl_essl::reflect::UniformStorage;

const NEAREST: u32 = 0x2600;
const LINEAR: u32 = 0x2601;
const NEAREST_MIPMAP_NEAREST: u32 = 0x2700;
const NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
const REPEAT: u32 = 0x2901;

mod depth_images;
#[cfg(test)]
mod float_tests;
mod images;
mod mip_sizes;

#[derive(Clone, Copy)]
pub(super) struct TextureSampling {
    wrap: [u32; 3],
    minification: u32,
    magnification: u32,
    lod: [f32; 2],
    base_level: u32,
    max_level: u32,
    compare_mode: u32,
    compare_func: u32,
}

impl Default for TextureSampling {
    fn default() -> Self {
        Self {
            wrap: [REPEAT; 3],
            minification: NEAREST_MIPMAP_LINEAR,
            magnification: LINEAR,
            lod: [-1000.0, 1000.0],
            base_level: 0,
            max_level: 1000,
            compare_mode: 0,
            compare_func: 0x0203,
        }
    }
}

impl TextureSampling {
    pub(super) fn mip_bounds(self) -> (u32, u32) {
        (self.base_level, self.max_level)
    }

    fn uses_mipmaps(self) -> bool {
        matches!(self.minification, 0x2700..=0x2703)
    }

    pub(super) fn set(
        &mut self,
        profile: Profile,
        pname: u32,
        value: f64,
    ) -> Result<(), WebGlError> {
        let numeric = value.round();
        let integer = (0.0..=f64::from(i32::MAX))
            .contains(&numeric)
            .then_some(numeric as u32);
        let enum_value = |valid: fn(u32) -> bool| {
            integer
                .filter(|&value| valid(value))
                .ok_or(WebGlError::InvalidEnum)
        };
        let webgl2 = profile == Profile::WebGl2;
        match pname {
            0x2800 => self.magnification = enum_value(|value| matches!(value, NEAREST | LINEAR))?,
            0x2801 => {
                self.minification =
                    enum_value(|value| matches!(value, NEAREST | LINEAR | 0x2700..=0x2703))?
            },
            0x2802 => self.wrap[0] = enum_value(wrap_mode)?,
            0x2803 => self.wrap[1] = enum_value(wrap_mode)?,
            0x8072 if webgl2 => self.wrap[2] = enum_value(wrap_mode)?,
            0x813a if webgl2 => self.lod[0] = value as f32,
            0x813b if webgl2 => self.lod[1] = value as f32,
            0x813c if webgl2 => self.base_level = integer.ok_or(WebGlError::InvalidValue)?,
            0x813d if webgl2 => self.max_level = integer.ok_or(WebGlError::InvalidValue)?,
            0x884c if webgl2 => {
                self.compare_mode = enum_value(|value| matches!(value, 0 | 0x884e))?
            },
            0x884d if webgl2 => {
                self.compare_func = enum_value(|value| matches!(value, 0x0200..=0x0207))?
            },
            _ => return Err(WebGlError::InvalidEnum),
        }
        Ok(())
    }

    pub(super) fn get(self, profile: Profile, pname: u32) -> Result<Reply, WebGlError> {
        let webgl2 = profile == Profile::WebGl2;
        let integer = match pname {
            0x2800 => self.magnification,
            0x2801 => self.minification,
            0x2802 => self.wrap[0],
            0x2803 => self.wrap[1],
            0x8072 if webgl2 => self.wrap[2],
            0x813a if webgl2 => return Ok(Reply::Float(self.lod[0])),
            0x813b if webgl2 => return Ok(Reply::Float(self.lod[1])),
            0x813c if webgl2 => self.base_level,
            0x813d if webgl2 => self.max_level,
            0x884c if webgl2 => self.compare_mode,
            0x884d if webgl2 => self.compare_func,
            _ => return Err(WebGlError::InvalidEnum),
        };
        Ok(Reply::Int(i64::from(integer)))
    }

    fn integer_binding(self) -> [u32; 8] {
        let [s, t, r] = self.wrap;
        let [min_lod, max_lod] = self.lod.map(f32::to_bits);
        [s, t, r, self.minification, min_lod, max_lod, 0, 0]
    }

    fn integer_filters_complete(self) -> bool {
        self.magnification == NEAREST
            && matches!(self.minification, NEAREST | NEAREST_MIPMAP_NEAREST)
    }

    fn webgl1_npot_complete(self, [width, height]: [u32; 2]) -> bool {
        (width.is_power_of_two() && height.is_power_of_two())
            || (!self.uses_mipmaps() && self.wrap[..2] == [0x812f; 2])
    }

    fn clamped_lod(self) -> [f32; 2] {
        let min = self.lod[0].max(0.0).min(32.0);
        [min, self.lod[1].max(min).min(32.0)]
    }

    fn configured_sampler(
        self,
        compare: Option<wgpu::CompareFunction>,
        linear: bool,
        [min, max]: [f32; 2],
    ) -> wgpu::SamplerDescriptor<'static> {
        let filter = |requested| {
            if linear && requested {
                wgpu::FilterMode::Linear
            } else {
                wgpu::FilterMode::Nearest
            }
        };
        let address = |mode| match mode {
            REPEAT => wgpu::AddressMode::Repeat,
            0x8370 => wgpu::AddressMode::MirrorRepeat,
            _ => wgpu::AddressMode::ClampToEdge,
        };
        wgpu::SamplerDescriptor {
            label: Some("WebGL configured texture sampler"),
            compare,
            mag_filter: filter(self.magnification == LINEAR),
            min_filter: filter(matches!(self.minification, LINEAR | 0x2701 | 0x2703)),
            mipmap_filter: if linear && matches!(self.minification, 0x2702 | 0x2703) {
                wgpu::MipmapFilterMode::Linear
            } else {
                wgpu::MipmapFilterMode::Nearest
            },
            address_mode_u: address(self.wrap[0]),
            address_mode_v: address(self.wrap[1]),
            address_mode_w: address(self.wrap[2]),
            lod_min_clamp: min,
            lod_max_clamp: max,
            ..Default::default()
        }
    }
}

fn wrap_mode(value: u32) -> bool {
    matches!(value, REPEAT | 0x812f | 0x8370)
}

pub(super) struct SamplerView {
    pub(super) image_binding: u32,
    pub(super) sampler_binding: u32,
    pub(super) view: wgpu::TextureView,
    pub(super) native_sampler: wgpu::SamplerDescriptor<'static>,
    pub(super) integer_state: Option<[u32; 8]>,
    pub(super) mip_sizes: Option<mip_sizes::SamplerMipSizes>,
}

impl SamplerView {
    pub(super) fn uses_filtering(&self) -> bool {
        let sampler = &self.native_sampler;
        sampler.compare.is_none()
            && (sampler.min_filter == wgpu::FilterMode::Linear
                || sampler.mag_filter == wgpu::FilterMode::Linear
                || sampler.mipmap_filter == wgpu::MipmapFilterMode::Linear)
    }
}

pub(super) fn integer_class(class: SamplerClass) -> bool {
    matches!(class, SamplerClass::Sint | SamplerClass::Uint)
}

pub(super) fn view_dimension(kind: SamplerType) -> wgpu::TextureViewDimension {
    match kind.dimension {
        SamplerDimension::D2 => wgpu::TextureViewDimension::D2,
        SamplerDimension::Cube if integer_class(kind.class) => wgpu::TextureViewDimension::D2Array,
        SamplerDimension::Cube => wgpu::TextureViewDimension::Cube,
        SamplerDimension::D3 => wgpu::TextureViewDimension::D3,
        SamplerDimension::D2Array => wgpu::TextureViewDimension::D2Array,
    }
}

pub(super) fn sample_type(class: SamplerClass, filterable: bool) -> wgpu::TextureSampleType {
    match class {
        SamplerClass::Float => wgpu::TextureSampleType::Float { filterable },
        SamplerClass::Sint => wgpu::TextureSampleType::Sint,
        SamplerClass::Uint => wgpu::TextureSampleType::Uint,
        SamplerClass::Depth => wgpu::TextureSampleType::Depth,
    }
}

fn texture_class(format: wgpu::TextureFormat, features: wgpu::Features) -> Option<SamplerClass> {
    let aspect = format
        .has_depth_aspect()
        .then_some(wgpu::TextureAspect::DepthOnly);
    Some(match format.sample_type(aspect, Some(features))? {
        wgpu::TextureSampleType::Float { .. } => SamplerClass::Float,
        wgpu::TextureSampleType::Sint => SamplerClass::Sint,
        wgpu::TextureSampleType::Uint => SamplerClass::Uint,
        wgpu::TextureSampleType::Depth => SamplerClass::Depth,
    })
}

impl WebGlContext {
    pub(super) fn texture_parameter(&self, target: u32, pname: u32) -> Result<Reply, WebGlError> {
        let kind = self.texture_binding_kind(target)?;
        let id = self.bound_image_texture(kind)?;
        if !matches!(pname, 0x912f | 0x82df) {
            return self
                .texture_sampling
                .get(&id)
                .copied()
                .unwrap_or_default()
                .get(self.profile, pname);
        }
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidEnum);
        }
        let levels = self
            .textures
            .get(&id)
            .map_or(0, |image| image.immutable_levels);
        Ok(if pname == 0x912f {
            Reply::Bool(levels != 0)
        } else {
            Reply::Int(i64::from(levels))
        })
    }

    pub(super) fn resolve_sampler_views(
        &mut self,
        reflection: &ProgramReflection,
        sampler_texture_units: &[Option<u32>],
    ) -> Result<Vec<SamplerView>, WebGlError> {
        let mut views = Vec::with_capacity(reflection.samplers.len());
        let mut active_units = [None; MAX_TEXTURE_IMAGE_UNITS];
        for (index, sampler) in reflection.samplers.iter().enumerate() {
            let unit = sampler_texture_units
                .get(index)
                .copied()
                .flatten()
                .ok_or(WebGlError::InvalidOperation)? as usize;
            let active = reflection.active_uniforms.iter().any(|uniform| {
                uniform.storage
                    == (UniformStorage::Sampler {
                        sampler_index: index as u32,
                    })
            });
            let bound_unit = active_units
                .get_mut(unit)
                .ok_or(WebGlError::InvalidOperation)?;
            if active {
                if bound_unit.is_some_and(|kind| kind != sampler.kind) {
                    return Err(WebGlError::InvalidOperation);
                }
                *bound_unit = Some(sampler.kind);
            }
            let kind = match sampler.kind.dimension {
                SamplerDimension::D2 => TextureKind::Texture2D,
                SamplerDimension::Cube => TextureKind::TextureCube,
                SamplerDimension::D3 => TextureKind::Texture3D,
                SamplerDimension::D2Array => TextureKind::Texture2DArray,
            };
            let id = self.texture_units(kind)[unit];
            let texture = id.and_then(|id| self.textures.get(&id));
            let sampling = id
                .and_then(|id| self.texture_sampling.get(&id).copied())
                .unwrap_or_default();
            if active && texture.is_some_and(|texture| texture.kind != kind) {
                return Err(WebGlError::InvalidOperation);
            }
            let gpu = texture
                .and_then(|texture| texture.gpu.as_ref())
                .filter(|_| active);
            let integer = integer_class(sampler.kind.class);
            let depth = active && id.is_some_and(|id| self.depth_sampling_base(id, kind, sampling));
            let color_float = id
                .filter(|_| active && sampler.kind.class == SamplerClass::Float)
                .and_then(|id| {
                    let image = texture
                        .filter(|texture| sampling.base_level == 0 || texture.immutable_levels != 0)
                        .or_else(|| {
                            self.mutable_level_images(id, kind, sampling.base_level)
                                .map(|images| images[0])
                        })?;
                    let precision = FloatPrecision::for_storage(image.row.storage)?;
                    let linear = self.has_float_filtering(precision);
                    Some((id, [image.size.0, image.size.1], linear))
                });
            let mutable_float_mips = sampler.kind.class == SamplerClass::Float
                && matches!(kind, TextureKind::Texture2D | TextureKind::TextureCube)
                && sampling.uses_mipmaps()
                && texture.is_some_and(|texture| texture.row.storage.block_dimensions() == (1, 1))
                && id.and_then(|id| self.texture_levels.get(&id))
                    .is_some_and(|images| images.keys().any(|address| address.level > sampling.base_level));
            let view = if depth {
                self.depth_sampler_view(id.expect("active depth texture"), kind, sampler.kind, sampling)?
            } else if let Some((id, size, linear)) = color_float {
                let complete = (linear || sampling.integer_filters_complete())
                    && (self.profile == Profile::WebGl2 || sampling.webgl1_npot_complete(size));
                if complete {
                    self.mip_sampler_view(id, kind, sampler.kind, sampling)?
                } else {
                    None
                }
            } else if active && (integer || mutable_float_mips) {
                match id {
                    Some(id) => self.mip_sampler_view(id, kind, sampler.kind, sampling)?,
                    None => None,
                }
            } else if let Some(gpu) = gpu {
                if texture_class(gpu.texture.format(), self.canvas.device.features())
                    != Some(sampler.kind.class)
                {
                    return Err(WebGlError::InvalidOperation);
                }
                if sampler.kind.class == SamplerClass::Depth {
                    Some(gpu.texture.create_view(&wgpu::TextureViewDescriptor {
                        aspect: wgpu::TextureAspect::DepthOnly,
                        dimension: Some(view_dimension(sampler.kind)),
                        ..Default::default()
                    }))
                } else {
                    let last = gpu.texture.mip_level_count() - 1;
                    let base = sampling.base_level.min(last);
                    let max = if sampling.uses_mipmaps() { sampling.max_level.clamp(base, last) } else { base };
                    if self.framebuffer_samples_image(id.expect("bound texture"), base..=max) {
                        return Err(WebGlError::InvalidOperation);
                    }
                    Some(if base == 0 && max == last {
                        gpu.view.clone()
                    } else {
                        gpu.texture.create_view(&wgpu::TextureViewDescriptor {
                            dimension: Some(view_dimension(sampler.kind)),
                            base_mip_level: base,
                            mip_level_count: Some(max - base + 1),
                            ..Default::default()
                        })
                    })
                }
            } else {
                None
            };
            let complete = view.is_some();
            let view = view.unwrap_or_else(|| {
                self.incomplete_textures
                    .entry(sampler.kind)
                    .or_insert_with(|| {
                        incomplete_texture(&self.canvas.device, &self.canvas.queue, sampler.kind)
                    })
                    .clone()
            });
            let shadow = sampler.kind.class == SamplerClass::Depth;
            let native_sampler = if depth {
                sampling.depth_sampler(shadow, complete, self.has_legacy_depth_textures())
            } else if let Some((_, _, linear)) = color_float.filter(|_| complete) {
                sampling.configured_sampler(None, linear, sampling.clamped_lod())
            } else {
                wgpu::SamplerDescriptor {
                    label: Some("WebGL native sampler"),
                    compare: shadow.then_some(wgpu::CompareFunction::Never),
                    ..Default::default()
                }
            };
            views.push(SamplerView {
                image_binding: sampler.image_binding,
                sampler_binding: sampler.sampler_binding,
                view,
                native_sampler,
                integer_state: integer.then(|| sampling.integer_binding()),
                mip_sizes: reflection
                    .mip_sizes
                    .as_ref()
                    .filter(|table| table.samplers.contains(&index))
                    .map(|table| self.sampler_mip_sizes(id, kind, sampling, table.binding)),
            });
        }
        Ok(views)
    }
}

/// Complete but otherwise absent resources return opaque black of the
/// sampler's numeric class, rather than binding an incompatible RGBA view.
fn incomplete_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    kind: SamplerType,
) -> wgpu::TextureView {
    let layers = if kind.dimension == SamplerDimension::Cube {
        6
    } else {
        1
    };
    let size = wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: layers,
    };
    let (format, pixel) = match kind.class {
        SamplerClass::Float => (wgpu::TextureFormat::Rgba8Unorm, Some([0, 0, 0, 255])),
        SamplerClass::Sint => (wgpu::TextureFormat::Rgba8Sint, Some([0, 0, 0, 1])),
        SamplerClass::Uint => (wgpu::TextureFormat::Rgba8Uint, Some([0, 0, 0, 1])),
        SamplerClass::Depth => (wgpu::TextureFormat::Depth32Float, None),
    };
    let usage = if pixel.is_some() {
        wgpu::TextureUsages::COPY_DST
    } else {
        wgpu::TextureUsages::RENDER_ATTACHMENT
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("WebGL incomplete texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: if kind.dimension == SamplerDimension::D3 {
            wgpu::TextureDimension::D3
        } else {
            wgpu::TextureDimension::D2
        },
        format,
        usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    if let Some(pixel) = pixel {
        queue.write_texture(
            texture.as_image_copy(),
            &pixel.repeat(layers as usize),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            size,
        );
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(view_dimension(kind)),
        ..Default::default()
    })
}
