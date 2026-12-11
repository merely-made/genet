// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::framebuffers::FramebufferAttachment;

impl TextureSampling {
    pub(super) fn depth_sampler(
        self,
        shadow: bool,
        complete: bool,
        filterable_float: bool,
    ) -> wgpu::SamplerDescriptor<'static> {
        let compare = shadow.then(|| {
            if complete {
                match self.compare_func {
                    0x0200 => wgpu::CompareFunction::Never,
                    0x0201 => wgpu::CompareFunction::Less,
                    0x0202 => wgpu::CompareFunction::Equal,
                    0x0203 => wgpu::CompareFunction::LessEqual,
                    0x0204 => wgpu::CompareFunction::Greater,
                    0x0205 => wgpu::CompareFunction::NotEqual,
                    0x0206 => wgpu::CompareFunction::GreaterEqual,
                    _ => wgpu::CompareFunction::Always,
                }
            } else {
                wgpu::CompareFunction::Never
            }
        });
        let filter = |linear| {
            if (shadow || filterable_float) && linear {
                wgpu::FilterMode::Linear
            } else {
                wgpu::FilterMode::Nearest
            }
        };
        let address = |mode| match mode {
            0x2901 => wgpu::AddressMode::Repeat,
            0x8370 => wgpu::AddressMode::MirrorRepeat,
            _ => wgpu::AddressMode::ClampToEdge,
        };
        // Legacy images have no additional mip levels. Leave native LOD
        // unclamped so the hardware still distinguishes min from mag.
        let [min, max] = if filterable_float {
            [0.0, 32.0]
        } else if self.uses_mipmaps() {
            let min = self.lod[0].max(0.0).min(32.0);
            [min, self.lod[1].max(min).min(32.0)]
        } else {
            [0.0, 0.0]
        };
        wgpu::SamplerDescriptor {
            label: Some("WebGL depth texture sampler"),
            compare,
            mag_filter: filter(self.magnification == LINEAR),
            min_filter: filter(matches!(self.minification, LINEAR | 0x2701 | 0x2703)),
            mipmap_filter: if (shadow || filterable_float)
                && matches!(self.minification, 0x2702 | 0x2703)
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

#[derive(Clone, Copy)]
struct DepthLayer<'a> {
    texture: &'a wgpu::Texture,
    mip: u32,
    layer: u32,
}

struct DepthImages<'a> {
    size: (u32, u32),
    base: u32,
    levels: Vec<Vec<DepthLayer<'a>>>,
    direct: Option<DepthLayer<'a>>,
}

impl WebGlContext {
    pub(super) fn depth_sampling_base(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        sampling: TextureSampling,
    ) -> bool {
        let allocation = self.textures.get(&id);
        if let Some(object) = allocation.filter(|object| {
            object.immutable_levels != 0
                || (kind != TextureKind::TextureCube && sampling.base_level == 0)
        }) {
            return object.row.is_depth();
        }
        self.texture_levels.get(&id).is_some_and(|images| {
            images.iter().any(|(address, object)| {
                address.level == sampling.base_level && object.row.is_depth()
            })
        })
    }

    pub(super) fn depth_sampler_view(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        sampler: SamplerType,
        sampling: TextureSampling,
    ) -> Result<Option<wgpu::TextureView>, WebGlError> {
        let Some(images) = self.depth_sample_images(id, kind, sampling) else {
            return Ok(None);
        };
        let shadow = sampler.class == SamplerClass::Depth;
        let comparing = sampling.compare_mode != 0;
        if self.has_legacy_depth_textures() {
            let power_of_two = images.size.0.is_power_of_two() && images.size.1.is_power_of_two();
            if !power_of_two && (sampling.uses_mipmaps() || sampling.wrap[..2] != [0x812f; 2]) {
                return Ok(None);
            }
        } else if !comparing && !sampling.integer_filters_complete() {
            return Ok(None);
        }
        let highest = images.base + images.levels.len() as u32 - 1;
        if self
            .bound_framebuffer
            .and_then(|id| self.framebuffers.get(&id))
            .is_some_and(|framebuffer| {
                framebuffer.attachments().any(|attachment| {
                    matches!(attachment, FramebufferAttachment::Texture(bound) if bound.id == id
                    && (images.base..=highest).contains(&(bound.level as u32)))
                })
            })
            || shadow != comparing
            || integer_class(sampler.class)
        {
            return Err(WebGlError::InvalidOperation);
        }
        let dimension = view_dimension(sampler);
        if shadow && let Some(source) = images.direct {
            return Ok(Some(source.texture.create_view(
                &wgpu::TextureViewDescriptor {
                    aspect: wgpu::TextureAspect::DepthOnly,
                    dimension: Some(dimension),
                    base_mip_level: source.mip,
                    mip_level_count: Some(images.levels.len() as u32),
                    ..Default::default()
                },
            )));
        }
        Ok(Some(resolve_depth_images(
            &self.canvas,
            images,
            dimension,
            shadow,
        )))
    }

    fn depth_sample_images(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        sampling: TextureSampling,
    ) -> Option<DepthImages<'_>> {
        let base = sampling.base_level;
        if let Some(object) = self
            .textures
            .get(&id)
            .filter(|image| image.immutable_levels != 0)
        {
            let texture = &object.gpu.as_ref()?.texture;
            let last = object.immutable_levels - 1;
            let base = base.min(last);
            if sampling.max_level.min(last) < base {
                return None;
            }
            let max = if sampling.uses_mipmaps() {
                sampling.max_level.min(last)
            } else {
                base
            };
            let levels = (base..=max)
                .map(|mip| {
                    (0..object.depth_or_layers)
                        .map(|layer| DepthLayer {
                            texture,
                            mip,
                            layer,
                        })
                        .collect()
                })
                .collect();
            return Some(DepthImages {
                size: (
                    (object.size.0 >> base).max(1),
                    (object.size.1 >> base).max(1),
                ),
                base,
                levels,
                direct: Some(DepthLayer {
                    texture,
                    mip: base,
                    layer: 0,
                }),
            });
        }
        let first = self.mutable_level_images(id, kind, base)?[0];
        let gpu = first.gpu.as_ref()?;
        let size = first.size;
        if sampling.max_level < base {
            return None;
        }
        let max = if sampling.uses_mipmaps() {
            sampling.max_level.min(base + size.0.max(size.1).ilog2())
        } else {
            base
        };
        let mut levels = Vec::new();
        for level in base..=max {
            let expected = (
                (size.0 >> (level - base)).max(1),
                (size.1 >> (level - base)).max(1),
            );
            let mut layers = Vec::new();
            for image in self.mutable_level_images(id, kind, level)? {
                if image.size != expected
                    || image.depth_or_layers != first.depth_or_layers
                    || !image.row.same_cube_format(first.row)
                {
                    return None;
                }
                let texture = &image.gpu.as_ref()?.texture;
                layers.extend((0..image.depth_or_layers).map(|layer| DepthLayer {
                    texture,
                    layer,
                    mip: 0,
                }));
            }
            levels.push(layers);
        }
        Some(DepthImages {
            size,
            base,
            levels,
            direct: (max == base && kind != TextureKind::TextureCube).then_some(DepthLayer {
                texture: &gpu.texture,
                mip: 0,
                layer: 0,
            }),
        })
    }
}

fn resolve_depth_images(
    canvas: &WebGlCanvas,
    images: DepthImages<'_>,
    dimension: wgpu::TextureViewDimension,
    shadow: bool,
) -> wgpu::TextureView {
    let format = if shadow {
        images.levels[0][0].texture.format()
    } else {
        wgpu::TextureFormat::R32Float
    };
    let device = &canvas.device;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("WebGL resolved depth sampling images"),
        size: wgpu::Extent3d {
            width: images.size.0,
            height: images.size.1,
            depth_or_array_layers: images.levels[0].len() as u32,
        },
        mip_level_count: images.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("WebGL native depth sample for projection"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let pipeline = depth_projection_pipeline(device, &layout, format, shadow);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("WebGL project authoritative depth for sampling"),
    });
    // Take a same-queue snapshot for this draw. Redefinition, uploads,
    // clears and framebuffer draws all touch these native source images.
    for (mip, layers) in images.levels.into_iter().enumerate() {
        for (layer, source) in layers.into_iter().enumerate() {
            let source = depth_slice(source, wgpu::TextureAspect::DepthOnly);
            let output = depth_slice(
                DepthLayer {
                    texture: &texture,
                    mip: mip as u32,
                    layer: layer as u32,
                },
                wgpu::TextureAspect::All,
            );
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("WebGL depth image source"),
                layout: &layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source),
                }],
            });
            let color = [(!shadow).then_some(wgpu::RenderPassColorAttachment {
                view: &output,
                depth_slice: None,
                resolve_target: None,
                ops: renderbuffers::clear_to(wgpu::Color::TRANSPARENT),
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WebGL project one native depth subresource"),
                color_attachments: if shadow { &[] } else { &color },
                depth_stencil_attachment: shadow.then_some(
                    wgpu::RenderPassDepthStencilAttachment {
                        view: &output,
                        depth_ops: Some(renderbuffers::clear_to(0.0)),
                        stencil_ops: None,
                    },
                ),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
    canvas.queue.submit([encoder.finish()]);
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(dimension),
        aspect: if shadow {
            wgpu::TextureAspect::DepthOnly
        } else {
            wgpu::TextureAspect::All
        },
        ..Default::default()
    })
}

fn depth_slice(image: DepthLayer<'_>, aspect: wgpu::TextureAspect) -> wgpu::TextureView {
    image.texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        aspect,
        base_mip_level: image.mip,
        mip_level_count: Some(1),
        base_array_layer: image.layer,
        array_layer_count: Some(1),
        ..Default::default()
    })
}

fn depth_projection_pipeline(
    device: &wgpu::Device,
    bind: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    shadow: bool,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("WebGL native depth texture projection"),
        source: wgpu::ShaderSource::Wgsl(include_str!("depth_sampling.wgsl").into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("WebGL depth texture projection pipeline layout"),
        bind_group_layouts: &[Some(bind)],
        immediate_size: 0,
    });
    let color = [Some(wgpu::ColorTargetState {
        format,
        blend: None,
        write_mask: wgpu::ColorWrites::RED,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("WebGL depth texture projection pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: shadow.then_some(wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(if shadow { "depth_main" } else { "scalar_main" }),
            compilation_options: Default::default(),
            targets: if shadow { &[] } else { &color },
        }),
        cache: None,
        multiview_mask: None,
    })
}
