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
mod views;
pub(super) use views::SamplingViews;
mod mip_sizes;

#[derive(Clone, Copy)]
pub(super) struct TextureSampling {
    anisotropy: f32,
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
            anisotropy: 1.0,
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
        extensions: &extensions::ExtensionState,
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
            0x84fe if extensions.has(extensions::ANISOTROPIC) => {
                if value < 1.0 || !value.is_finite() {
                    return Err(WebGlError::InvalidValue);
                }
                self.anisotropy = value.min(16.0) as f32;
            },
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

    pub(super) fn get(
        self,
        profile: Profile,
        extensions: &extensions::ExtensionState,
        pname: u32,
    ) -> Result<Reply, WebGlError> {
        let webgl2 = profile == Profile::WebGl2;
        let integer = match pname {
            0x84fe if extensions.has(extensions::ANISOTROPIC) => {
                return Ok(Reply::Float(self.anisotropy));
            },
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
        // wgpu requires all-linear filtering when the clamp exceeds one.
        // Non-mipmapped LINEAR views already span just the base level.
        let anisotropy_clamp = if linear
            && self.magnification == LINEAR
            && matches!(self.minification, LINEAR | 0x2703)
        {
            self.anisotropy.round() as u16
        } else {
            1
        };
        wgpu::SamplerDescriptor {
            label: Some("WebGL configured texture sampler"),
            anisotropy_clamp,
            compare,
            mag_filter: filter(self.magnification == LINEAR),
            min_filter: filter(matches!(self.minification, LINEAR | 0x2701 | 0x2703)),
            mipmap_filter: if anisotropy_clamp > 1
                || (linear && matches!(self.minification, 0x2702 | 0x2703))
            {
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

#[derive(Clone, PartialEq)]
pub(super) struct SamplerView {
    pub(super) texture: Option<WebGlTextureId>,
    pub(super) image_binding: u32,
    pub(super) sampler_binding: u32,
    pub(super) view: allocation::View,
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
    pub(super) fn sampler_command(
        &mut self,
        command: webgl_api::SamplerCommand,
    ) -> Result<Reply, WebGlError> {
        use webgl_api::SamplerCommand::*;
        match command {
            Create => {
                let id = self.allocate_object(ObjectKind::Sampler);
                self.sampler_objects.insert(id, TextureSampling::default());
                Ok(Reply::Object(id))
            },
            Bind { unit, sampler } => {
                if unit >= self.texture_image_units() {
                    return Err(WebGlError::InvalidValue);
                }
                self.bound_samplers[unit as usize] = self
                    .optional_object(sampler, ObjectKind::Sampler)?
                    .map(ObjectId);
                Ok(Reply::None)
            },
            Parameter { sampler, pname } | SetParameter { sampler, pname, .. } => {
                let state = self
                    .sampler_objects
                    .get_mut(&sampler)
                    .ok_or(WebGlError::InvalidOperation)?;
                // Base and maximum mip levels belong to the texture alone.
                if matches!(pname, 0x813c | 0x813d) {
                    return Err(WebGlError::InvalidEnum);
                }
                if let SetParameter { value, .. } = command {
                    state.set(self.profile, &self.extensions, pname, value)?;
                    Ok(Reply::None)
                } else {
                    state.get(self.profile, &self.extensions, pname)
                }
            },
        }
    }

    pub(super) fn texture_parameter(&self, target: u32, pname: u32) -> Result<Reply, WebGlError> {
        let kind = self.texture_binding_kind(target)?;
        let id = self.bound_image_texture(kind)?;
        if !matches!(pname, 0x912f | 0x82df) {
            return self
                .texture_sampling
                .get(&id)
                .copied()
                .unwrap_or_default()
                .get(self.profile, &self.extensions, pname);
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
        for (index, binding) in checked_units(reflection, sampler_texture_units).enumerate() {
            let (sampler, unit, active) = binding?;
            let kind = match sampler.kind.dimension {
                SamplerDimension::D2 => TextureKind::Texture2D,
                SamplerDimension::Cube => TextureKind::TextureCube,
                SamplerDimension::D3 => TextureKind::Texture3D,
                SamplerDimension::D2Array => TextureKind::Texture2DArray,
            };
            let id = self.texture_units(kind)[unit];
            let texture = id.and_then(|id| self.textures.get(&id));
            let texture_state = id
                .and_then(|id| self.texture_sampling.get(&id).copied())
                .unwrap_or_default();
            // The same effective state drives completeness, native samplers
            // and the integer address calculations in the shader.
            let sampling = match self.bound_samplers[unit] {
                Some(key) => TextureSampling {
                    base_level: texture_state.base_level,
                    max_level: texture_state.max_level,
                    ..self.sampler_objects[&key]
                },
                None => texture_state,
            };
            if active && texture.is_some_and(|texture| texture.kind != kind) {
                return Err(WebGlError::InvalidOperation);
            }
            let integer = integer_class(sampler.kind.class);
            let depth = active && id.is_some_and(|id| self.depth_sampling_base(id, kind, sampling));
            let (view, linear) = match id.filter(|_| active) {
                Some(id) if depth => (
                    self.depth_sampler_view(id, kind, sampler.kind, sampling)?,
                    false,
                ),
                Some(id) => self.color_sampler_view(id, kind, sampler.kind, sampling)?,
                None => (None, false),
            };
            let complete = view.is_some();
            let view = match view {
                Some(view) => view,
                None => match self.incomplete_textures.entry(sampler.kind) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
                    std::collections::hash_map::Entry::Vacant(entry) => entry
                        .insert(incomplete_texture(
                            &self.canvas.device,
                            &self.canvas.queue,
                            sampler.kind,
                        )?)
                        .clone(),
                },
            };
            let shadow = sampler.kind.class == SamplerClass::Depth;
            let native_sampler = if depth {
                sampling.depth_sampler(shadow, complete, self.has_legacy_depth_textures())
            } else if complete && !integer {
                sampling.configured_sampler(None, linear, sampling.clamped_lod())
            } else {
                wgpu::SamplerDescriptor {
                    label: Some("WebGL native sampler"),
                    compare: shadow.then_some(wgpu::CompareFunction::Never),
                    ..Default::default()
                }
            };
            views.push(SamplerView {
                texture: id,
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
    device: &crate::WebGlDevice,
    queue: &wgpu::Queue,
    kind: SamplerType,
) -> Result<allocation::View, WebGlError> {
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
    let texture = allocation::texture(
        device,
        &wgpu::TextureDescriptor {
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
        },
    )?;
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
    Ok(texture.retained_view(&wgpu::TextureViewDescriptor {
        dimension: Some(view_dimension(kind)),
        ..Default::default()
    }))
}

// Program validation and drawing must agree on conflicting active sampler
// types. Checking assignments alone needs neither GPU views nor a current program.
pub(super) fn checked_units<'a>(
    reflection: &'a ProgramReflection,
    sampler_texture_units: &'a [Option<u32>],
) -> impl Iterator<Item = Result<(&'a crate::shader::SamplerReflection, usize, bool), WebGlError>> + 'a {
    let mut active_units = [None; MAX_TEXTURE_IMAGE_UNITS];
    reflection
        .samplers
        .iter()
        .enumerate()
        .map(move |(index, sampler)| {
            let unit = sampler_texture_units
                .get(index)
                .copied()
                .flatten()
                .ok_or(WebGlError::InvalidOperation)? as usize;
            let active = reflection.active_uniforms.iter().any(|uniform| {
                matches!(uniform.storage, UniformStorage::Sampler { sampler_index }
                    if (sampler_index..sampler_index + uniform.size).contains(&(index as u32)))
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
            Ok((sampler, unit, active))
        })
}
