// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::texture_images::ImageAddress;

impl WebGlContext {
    pub(super) fn color_sampler_view(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        sampler: SamplerType,
        sampling: TextureSampling,
    ) -> Result<(Option<allocation::View>, bool), WebGlError> {
        // Mutable textures need not define level zero. Resolve the effective
        // base before deciding format compatibility, filtering or completeness.
        let image = self
            .textures
            .get(&id)
            .filter(|image| image.immutable_levels != 0 || sampling.base_level == 0)
            .or_else(|| {
                self.mutable_level_images(id, kind, sampling.base_level)
                    .map(|images| images[0])
            });
        let Some(image) = image else {
            return Ok((None, false));
        };
        let Some(gpu) = &image.gpu else {
            return Ok((None, false));
        };
        self.require_sampling_class(gpu, sampler.class)?;
        let linear = sampler.class == SamplerClass::Float
            && FloatPrecision::for_storage(image.row.storage)
                .is_none_or(|precision| self.has_float_filtering(precision));
        if (!linear && !sampling.integer_filters_complete())
            || (self.profile == Profile::WebGl1
                && !sampling.webgl1_npot_complete([image.size.0, image.size.1]))
        {
            return Ok((None, false));
        }
        Ok((self.mip_sampler_view(id, kind, sampler, sampling)?, linear))
    }

    fn mip_sampler_view(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        sampler: SamplerType,
        sampling: TextureSampling,
    ) -> Result<Option<allocation::View>, WebGlError> {
        let dimension = view_dimension(sampler);
        let only_base = sampler.class == SamplerClass::Float && !sampling.uses_mipmaps();
        // Immutable storage and compressed chains assembled at upload
        // already have a native view spanning their levels. The typed cube
        // entry point also stores all six faces together.
        if let Some(image) = self.textures.get(&id).filter(|image| {
            image.immutable_levels != 0
                || image.row.storage.block_dimensions() != (1, 1)
                || (kind == TextureKind::TextureCube && !self.texture_levels.contains_key(&id))
        }) {
            let Some(gpu) = &image.gpu else {
                return Ok(None);
            };
            let last = gpu.texture.mip_level_count() - 1;
            let base = sampling.base_level.min(last);
            if image.immutable_levels == 0 {
                // The preassembled mutable texture ends at the first gap.
                // Unlike immutable storage, its allocation cannot clamp away
                // a missing tail that the minification filter requires.
                let largest = image.size.0.max(image.size.1);
                if sampling.base_level > last
                    || sampling.max_level < base
                    || (sampling.uses_mipmaps() && last < sampling.max_level.min(largest.ilog2()))
                {
                    return Ok(None);
                }
            }
            let max = if only_base {
                base
            } else {
                sampling.max_level.clamp(base, last)
            };
            if self.framebuffer_samples_image(id, base..=max) {
                return Err(WebGlError::InvalidOperation);
            }
            return self
                .sampling_views
                .resolve(id, (dimension, base, max, false), || {
                    Ok(gpu.texture.retained_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(dimension),
                        base_mip_level: base,
                        mip_level_count: Some(max - base + 1),
                        ..Default::default()
                    }))
                });
        }
        let base = sampling.base_level;
        let Some(images) = self.mutable_level_images(id, kind, base) else {
            return Ok(None);
        };
        let image = images[0];
        let Some(gpu) = &image.gpu else {
            return Ok(None);
        };
        if kind == TextureKind::TextureCube && image.size.0 != image.size.1 {
            return Ok(None);
        }
        let mipmaps_required = sampling.uses_mipmaps();
        if sampling.max_level < base {
            return Ok(None);
        }

        let extent = sampling_extent(image, kind, 0);
        let max = if only_base {
            base
        } else {
            sampling.last_level(image, kind)
        };
        let mut levels = Vec::with_capacity((max - base + 1) as usize);
        for level in base..=max {
            let images = self.matching_mip(id, kind, image, base, level);
            let Some(images) = images else {
                if level == base || mipmaps_required {
                    return Ok(None);
                }
                // The non-mipmap filter only needs the base image. Keep
                // the contiguous levels that can still serve texelFetch.
                break;
            };
            levels.push(images);
        }
        if self.framebuffer_samples_image(id, base..=base + levels.len() as u32 - 1) {
            return Err(WebGlError::InvalidOperation);
        }
        if levels.len() == 1 && kind != TextureKind::TextureCube {
            return Ok(Some(gpu.texture.retain(gpu.view.clone())));
        }

        // Validate completeness and feedback above even on hits.
        self.sampling_views.resolve(
            id,
            (dimension, base, base + levels.len() as u32 - 1, false),
            || {
                let texture = allocation::texture(
                    &self.canvas.device,
                    &wgpu::TextureDescriptor {
                        label: Some("WebGL mutable sampling mip chain"),
                        size: extent,
                        mip_level_count: levels.len() as u32,
                        sample_count: 1,
                        dimension: gpu.texture.dimension(),
                        format: gpu.texture.format(),
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    },
                )?;
                let mut encoder =
                    self.canvas
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("WebGL mutable sampling image copies"),
                        });
                for (level, images) in levels.into_iter().enumerate() {
                    for (face, source) in images.into_iter().enumerate() {
                        let source = &source.gpu.as_ref().expect("checked mip source").texture;
                        encoder.copy_texture_to_texture(
                            source.as_image_copy(),
                            wgpu::TexelCopyTextureInfo {
                                texture: &texture,
                                mip_level: level as u32,
                                origin: wgpu::Origin3d {
                                    x: 0,
                                    y: 0,
                                    z: face as u32,
                                },
                                aspect: wgpu::TextureAspect::All,
                            },
                            source.size(),
                        );
                    }
                }
                self.canvas.queue.submit([encoder.finish()]);
                Ok(texture.retained_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(dimension),
                    ..Default::default()
                }))
            },
        )
    }

    // GLES 3.0 section 4.4.4.1: an immutable attachment only needs a defined
    // image. A non-base mutable attachment needs the entire mip chain,
    // regardless of the minification filter selected for sampling.
    pub(in crate::webgl) fn attachment_mip_complete(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        level: u32,
    ) -> bool {
        if self
            .textures
            .get(&id)
            .is_some_and(|image| image.immutable_levels != 0)
        {
            return true;
        }
        let sampling = self.texture_sampling.get(&id).copied().unwrap_or_default();
        let base = sampling.base_level;
        if level < base || level > sampling.max_level {
            return false;
        }
        if self.profile == Profile::WebGl1 {
            // OES_fbo_render_mipmap lifts the level restriction. WebGL 1
            // still requires the cube to have all six matching base faces.
            return kind != TextureKind::TextureCube
                || self
                    .textures
                    .get(&id)
                    .is_some_and(|image| image.gpu.is_some() && image.size.0 == image.size.1);
        }
        if level == base {
            return true;
        }
        let Some(images) = self.mutable_level_images(id, kind, base) else {
            return false;
        };
        let image = images[0];
        if image.gpu.is_none() || (kind == TextureKind::TextureCube && image.size.0 != image.size.1)
        {
            return false;
        }
        let last = sampling.last_level(image, kind);
        level <= last
            && (base..=last).all(|mip| self.matching_mip(id, kind, image, base, mip).is_some())
    }

    fn matching_mip(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        image: &TextureObject,
        base: u32,
        level: u32,
    ) -> Option<Vec<&TextureObject>> {
        let expected = sampling_extent(image, kind, level - base);
        self.mutable_level_images(id, kind, level).filter(|images| {
            images.iter().all(|other| {
                other.gpu.is_some()
                    && other.row.same_cube_format(image.row)
                    && sampling_extent(other, kind, 0) == expected
            })
        })
    }

    fn require_sampling_class(
        &self,
        gpu: &TextureGpu,
        class: SamplerClass,
    ) -> Result<(), WebGlError> {
        if texture_class(gpu.texture.format(), self.canvas.device.features()) == Some(class) {
            Ok(())
        } else {
            Err(WebGlError::InvalidOperation)
        }
    }

    pub(super) fn mutable_level_images(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        level: u32,
    ) -> Option<Vec<&TextureObject>> {
        let levels = self.texture_levels.get(&id);
        if kind == TextureKind::TextureCube {
            let levels = levels?;
            return (0..6)
                .map(|face| {
                    levels.get(&ImageAddress {
                        level,
                        face: Some(face),
                    })
                })
                .collect();
        }
        let image = if level == 0 {
            self.textures.get(&id)?
        } else {
            levels?.get(&ImageAddress { level, face: None })?
        };
        Some(vec![image])
    }
}

impl TextureSampling {
    pub(super) fn last_level(self, image: &TextureObject, kind: TextureKind) -> u32 {
        let mut longest = image.size.0.max(image.size.1);
        if kind == TextureKind::Texture3D {
            longest = longest.max(image.depth_or_layers);
        }
        self.max_level.min(self.base_level + longest.max(1).ilog2())
    }
}

fn sampling_extent(image: &TextureObject, kind: TextureKind, level: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: (image.size.0 >> level).max(1),
        height: (image.size.1 >> level).max(1),
        depth_or_array_layers: match kind {
            TextureKind::Texture2D => 1,
            TextureKind::TextureCube => 6,
            TextureKind::Texture3D => (image.depth_or_layers >> level).max(1),
            TextureKind::Texture2DArray => image.depth_or_layers,
        },
    }
}
