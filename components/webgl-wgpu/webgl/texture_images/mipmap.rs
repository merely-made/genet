// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl WebGlContext {
    pub(in crate::webgl) fn generate_mipmap(&mut self, target: u32) -> Result<Reply, WebGlError> {
        let kind = self.texture_binding_kind(target)?;
        let layers = match kind {
            TextureKind::Texture2D => 1,
            TextureKind::TextureCube => 6,
            _ => return Err(WebGlError::InvalidOperation),
        };
        let id = self.bound_image_texture(kind)?;
        let sampling = self.texture_sampling.get(&id).copied().unwrap_or_default();
        let (mut base, mut max) = sampling.mip_bounds();
        let immutable = self
            .textures
            .get(&id)
            .map_or(0, |image| image.immutable_levels);
        if immutable != 0 {
            base = base.min(immutable - 1);
            max = max.max(base).min(immutable - 1);
        }
        let first = self.image_at_level(id, kind, base as i32, 0)?;
        let size = first.size;
        let row = first.object.row;
        let device = &self.canvas.device;
        let features = row.storage.guaranteed_format_features(device.features());
        if row.is_depth()
            || row.is_legacy_float()
            || size.contains(&0)
            || (self.profile == Profile::WebGl1 && !size.iter().all(|n| n.is_power_of_two()))
            || (layers == 6 && size[0] != size[1])
            || max < base
            || !features
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
            || !features
                .allowed_usages
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return Err(WebGlError::InvalidOperation);
        }
        let face_images = (0..layers)
            .map(|layer| self.image_at_level(id, kind, base as i32, layer))
            .collect::<Result<Vec<_>, _>>()?;
        if face_images.iter().any(|face| {
            face.size != size || !row.same_cube_format(face.object.row) || face.object.gpu.is_none()
        }) {
            return Err(WebGlError::InvalidOperation);
        }
        let last = max.min(base + size[0].max(size[1]).ilog2());
        if last == base {
            return Ok(Reply::None);
        }
        let pipeline = mip_pipeline(device, row.storage);
        let layout = pipeline.get_bind_group_layout(0);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL mipmap encoder"),
        });
        let mut generated = Vec::new();
        for (face, source) in face_images.into_iter().enumerate() {
            let original = &source
                .object
                .gpu
                .as_ref()
                .expect("validated base image")
                .texture;
            let mut previous = MipSlice {
                texture: original.clone(),
                mip: source.gpu_level,
                layer: source.gpu_layer,
            };
            for level in base + 1..=last {
                let level_size = size.map(|side| (side >> (level - base)).max(1));
                let next = if immutable != 0 {
                    MipSlice {
                        texture: original.clone(),
                        mip: level,
                        layer: source.gpu_layer,
                    }
                } else {
                    let address = ImageAddress {
                        level,
                        face: (layers == 6).then_some(face as u32),
                    };
                    let object =
                        self.allocate_image(row, TextureKind::Texture2D, level_size, 0, false)?;
                    let texture = object.gpu.as_ref().expect("nonempty mip").texture.clone();
                    generated.push((address, object));
                    MipSlice {
                        texture,
                        mip: 0,
                        layer: 0,
                    }
                };
                let output = next.renderable(device, level_size);
                let source_view = previous.view();
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("WebGL mipmap source"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&source_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                    ],
                });
                let view = output.view();
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("WebGL mipmap reduction"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, 0..1);
                }
                if output.texture != next.texture {
                    encoder.copy_texture_to_texture(
                        output.copy(),
                        next.copy(),
                        output.texture.size(),
                    );
                }
                previous = next;
            }
        }
        self.canvas.queue.submit([encoder.finish()]);
        if !generated.is_empty() {
            self.texture_levels.entry(id).or_default().extend(generated);
        }
        self.finished = false;
        Ok(Reply::None)
    }
}

#[derive(Clone)]
struct MipSlice {
    texture: wgpu::Texture,
    mip: u32,
    layer: u32,
}

impl MipSlice {
    fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_mip_level: self.mip,
            mip_level_count: Some(1),
            base_array_layer: self.layer,
            array_layer_count: Some(1),
            ..Default::default()
        })
    }

    fn copy(&self) -> wgpu::TexelCopyTextureInfo<'_> {
        wgpu::TexelCopyTextureInfo {
            mip_level: self.mip,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: self.layer,
            },
            ..self.texture.as_image_copy()
        }
    }

    fn renderable(&self, device: &wgpu::Device, [width, height]: [u32; 2]) -> Self {
        if self
            .texture
            .usage()
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return self.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WebGL scratch target for sampled-only mipmap image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.texture.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Self {
            texture,
            mip: 0,
            layer: 0,
        }
    }
}

fn mip_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("WebGL mipmap reduction"),
        source: wgpu::ShaderSource::Wgsl(
            r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;

struct VertexOut { @builtin(position) position: vec4f, @location(0) uv: vec2f }

@vertex fn vertex(@builtin(vertex_index) index: u32) -> VertexOut {
    let uv = array<vec2f, 3>(vec2f(0, 0), vec2f(2, 0), vec2f(0, 2))[index];
    return VertexOut(vec4f(uv.x * 2 - 1, 1 - uv.y * 2, 0, 1), uv);
}

@fragment fn fragment(in: VertexOut) -> @location(0) vec4f {
    return textureSampleLevel(source, linear, in.uv, 0);
}
"#
            .into(),
        ),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("WebGL mipmap reduction"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
