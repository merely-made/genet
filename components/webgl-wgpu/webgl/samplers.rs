// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_essl::ast::{SamplerClass, SamplerDimension, SamplerType};
use webgl_essl::reflect::UniformStorage;

pub(super) struct SamplerView {
    pub(super) image_binding: u32,
    pub(super) sampler_binding: u32,
    pub(super) view: wgpu::TextureView,
    pub(super) compare: Option<wgpu::CompareFunction>,
}

pub(super) fn view_dimension(dimension: SamplerDimension) -> wgpu::TextureViewDimension {
    match dimension {
        SamplerDimension::D2 => wgpu::TextureViewDimension::D2,
        SamplerDimension::Cube => wgpu::TextureViewDimension::Cube,
        SamplerDimension::D3 => wgpu::TextureViewDimension::D3,
        SamplerDimension::D2Array => wgpu::TextureViewDimension::D2Array,
    }
}

pub(super) fn sample_type(class: SamplerClass) -> wgpu::TextureSampleType {
    match class {
        SamplerClass::Float => wgpu::TextureSampleType::Float { filterable: false },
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
            let binding = match sampler.kind.dimension {
                SamplerDimension::D2 => (
                    self.bound_texture_2d_units[unit],
                    Some(TextureKind::Texture2D),
                ),
                SamplerDimension::Cube => (
                    self.bound_texture_cube_units[unit],
                    Some(TextureKind::TextureCube),
                ),
                SamplerDimension::D3 | SamplerDimension::D2Array => (None, None),
            };
            let texture = binding.0.and_then(|id| self.textures.get(&id));
            if active && texture.is_some_and(|texture| Some(texture.kind) != binding.1) {
                return Err(WebGlError::InvalidOperation);
            }
            let gpu = texture
                .and_then(|texture| texture.gpu.as_ref())
                .filter(|_| active);
            let view = if let Some(gpu) = gpu {
                if texture_class(gpu.texture.format(), self.canvas.device.features())
                    != Some(sampler.kind.class)
                {
                    return Err(WebGlError::InvalidOperation);
                }
                if sampler.kind.class == SamplerClass::Depth {
                    gpu.texture.create_view(&wgpu::TextureViewDescriptor {
                        aspect: wgpu::TextureAspect::DepthOnly,
                        dimension: Some(view_dimension(sampler.kind.dimension)),
                        ..Default::default()
                    })
                } else {
                    gpu.view.clone()
                }
            } else {
                self.incomplete_textures
                    .entry(sampler.kind)
                    .or_insert_with(|| {
                        incomplete_texture(&self.canvas.device, &self.canvas.queue, sampler.kind)
                    })
                    .clone()
            };
            let compare = (sampler.kind.class == SamplerClass::Depth).then_some(if gpu.is_some() {
                wgpu::CompareFunction::LessEqual
            } else {
                wgpu::CompareFunction::Never
            });
            views.push(SamplerView {
                image_binding: sampler.image_binding,
                sampler_binding: sampler.sampler_binding,
                view,
                compare,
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
        dimension: Some(view_dimension(kind.dimension)),
        ..Default::default()
    })
}
