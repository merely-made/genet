// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::texture_images::ImageAddress;

impl WebGlContext {
    pub(super) fn mip_sampler_view(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        sampler: SamplerType,
        sampling: TextureSampling,
    ) -> Result<Option<wgpu::TextureView>, WebGlError> {
        let dimension = view_dimension(sampler);
        let filters_complete = !integer_class(sampler.class) || sampling.integer_filters_complete();
        let only_base = sampler.class == SamplerClass::Float && !sampling.uses_mipmaps();
        if let Some(texture) = self
            .textures
            .get(&id)
            .filter(|image| image.immutable_levels != 0)
        {
            let Some(gpu) = &texture.gpu else {
                return Ok(None);
            };
            self.require_sampling_class(gpu, sampler.class)?;
            if !filters_complete {
                return Ok(None);
            }
            let last = texture.immutable_levels - 1;
            let base = sampling.base_level.min(last);
            let max = if only_base {
                base
            } else {
                sampling.max_level.max(base).min(last)
            };
            if self.framebuffer_samples_image(id, base..=max) {
                return Err(WebGlError::InvalidOperation);
            }
            return Ok(Some(gpu.texture.create_view(
                &wgpu::TextureViewDescriptor {
                    dimension: Some(dimension),
                    base_mip_level: base,
                    mip_level_count: Some(max - base + 1),
                    ..Default::default()
                },
            )));
        }

        let base = sampling.base_level;
        let Some(images) = self.mutable_level_images(id, kind, base) else {
            return Ok(None);
        };
        let image = images[0];
        let Some(gpu) = &image.gpu else {
            return Ok(None);
        };
        self.require_sampling_class(gpu, sampler.class)?;
        let mipmaps_required = sampling.uses_mipmaps();
        if !filters_complete || (mipmaps_required && sampling.max_level < base) {
            return Ok(None);
        }

        let extent = sampling_extent(image, kind, 0);
        let largest = if kind == TextureKind::Texture3D {
            extent
                .width
                .max(extent.height)
                .max(extent.depth_or_array_layers)
        } else {
            extent.width.max(extent.height)
        };
        let max = if only_base {
            base
        } else {
            sampling.max_level.max(base).min(base + largest.ilog2())
        };
        let mut levels = Vec::with_capacity((max - base + 1) as usize);
        for level in base..=max {
            let expected = sampling_extent(image, kind, level - base);
            let images = self.mutable_level_images(id, kind, level).filter(|images| {
                images.iter().all(|other| {
                    other.gpu.is_some()
                        && other.row.same_cube_format(image.row)
                        && sampling_extent(other, kind, 0) == expected
                })
            });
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
        if levels.len() == 1 {
            if self.framebuffer_samples_image(id, base..=base) {
                return Err(WebGlError::InvalidOperation);
            }
            if kind != TextureKind::TextureCube {
                return Ok(Some(gpu.view.clone()));
            }
            if base == 0
                && let Some(gpu) = self.textures.get(&id).and_then(|image| image.gpu.as_ref())
            {
                // Independently defined cube faces are already combined at level zero.
                return Ok(Some(gpu.texture.create_view(
                    &wgpu::TextureViewDescriptor {
                        dimension: Some(dimension),
                        ..Default::default()
                    },
                )));
            }
        }
        if self.framebuffer_samples_image(id, base..=base + levels.len() as u32 - 1) {
            return Err(WebGlError::InvalidOperation);
        }

        // Mutable GL images can be defined separately, whereas a WebGPU view
        // needs one mip chain. Assemble it by same-format GPU copies; later
        // texture uploads and framebuffer writes are reflected on the next draw.
        let texture = self.canvas.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WebGL mutable sampling mip chain"),
            size: extent,
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: gpu.texture.dimension(),
            format: gpu.texture.format(),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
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
        Ok(Some(texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(dimension),
            ..Default::default()
        })))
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
