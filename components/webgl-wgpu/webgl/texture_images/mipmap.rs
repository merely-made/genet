// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl WebGlContext {
    pub(in crate::webgl) fn generate_mipmap(&mut self, target: u32) -> Result<Reply, WebGlError> {
        let kind = self.texture_binding_kind(target)?;
        let cube = kind == TextureKind::TextureCube;
        let volume = kind == TextureKind::Texture3D;
        let layered = volume || kind == TextureKind::Texture2DArray;
        let id = self.texture_for_write(kind)?;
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
        // Each cube face owns a separate mutable image. In contrast, a
        // layered texture owns one allocation per level, including all slices.
        let (sources, size) = if layered {
            let image = self.volume_at_level(id, kind, base as i32)?;
            let view = ImageView {
                object: image.object,
                gpu_level: image.gpu_level,
                gpu_layer: 0,
                size: [image.size[0], image.size[1]],
            };
            (vec![view], image.size)
        } else {
            let faces = if cube { 6 } else { 1 };
            let images = (0..faces)
                .map(|face| {
                    self.image_at_level(id, kind, base as i32, face)
                        .map_err(|_| WebGlError::InvalidOperation)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let [width, height] = images[0].size;
            (images, [width, height, 1])
        };
        let row = sources[0].object.row;
        let device = &self.canvas.device;
        let features = row.storage.guaranteed_format_features(device.features());
        if row.is_depth()
            || row.is_legacy_float()
            || size.contains(&0)
            || (self.profile == Profile::WebGl1 && !size.iter().all(|n| n.is_power_of_two()))
            || (cube && size[0] != size[1])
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
        if sources.iter().any(|face| {
            face.size != size[..2]
                || !row.same_cube_format(face.object.row)
                || face.object.gpu.is_none()
        }) {
            return Err(WebGlError::InvalidOperation);
        }
        let longest = size[0].max(size[1]).max(if volume { size[2] } else { 1 });
        let last = max.min(base + longest.ilog2());
        if last == base {
            return Ok(Reply::None);
        }
        let reduction = MipReduction::new(device, row.storage, volume);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL mipmap encoder"),
        });
        let mut generated = Vec::new();
        for (face, source) in sources.into_iter().enumerate() {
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
                let extent = volume::volume_mip_size(kind, size, level - base);
                let next = if immutable != 0 {
                    MipSlice {
                        texture: original.clone(),
                        mip: level,
                        layer: source.gpu_layer,
                    }
                } else {
                    let address = ImageAddress {
                        level,
                        face: cube.then_some(face as u32),
                    };
                    let object = if layered {
                        self.allocate_volume(row, kind, extent, 0, false)?
                    } else {
                        self.allocate_image(
                            row,
                            TextureKind::Texture2D,
                            [extent[0], extent[1]],
                            0,
                            false,
                        )?
                    };
                    let texture = object.gpu.as_ref().expect("nonempty mip").texture.clone();
                    generated.push((address, object));
                    MipSlice {
                        texture,
                        mip: 0,
                        layer: 0,
                    }
                };
                reduction.encode(&mut encoder, &previous, &next, extent)?;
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

struct MipReduction<'a> {
    device: &'a crate::WebGlDevice,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl<'a> MipReduction<'a> {
    fn new(device: &'a crate::WebGlDevice, format: wgpu::TextureFormat, volume: bool) -> Self {
        let pipeline = mip_pipeline(device, format, volume);
        let layout = pipeline.get_bind_group_layout(0);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            device,
            pipeline,
            layout,
            sampler,
        }
    }

    fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        previous: &MipSlice,
        next: &MipSlice,
        extent: [u32; 3],
    ) -> Result<(), WebGlError> {
        let volume = previous.texture.dimension() == wgpu::TextureDimension::D3;
        // Array layers are independent 2D images. A volume instead
        // filters continuously in z, including when x and y are 1.
        let [width, height, depth] = extent;
        let layers = if volume { 1 } else { depth };
        for layer in 0..layers {
            let src = previous.at_layer(layer);
            let dst = next.at_layer(layer);
            let source_view = src.view();
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("WebGL mipmap source"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: if volume { 2 } else { 0 },
                        resource: wgpu::BindingResource::TextureView(&source_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            let output = dst.renderable(self.device, [width, height])?;
            let view = output.view();
            let slices = if volume { depth } else { 1 };
            for slice in 0..slices {
                let depth_slice =
                    (output.texture.dimension() == wgpu::TextureDimension::D3).then_some(slice);
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("WebGL mipmap reduction"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, slice..slice + 1);
                }
                if output.texture != dst.texture {
                    let mut dest = dst.copy();
                    dest.origin.z += slice;
                    encoder.copy_texture_to_texture(output.copy(), dest, output.texture.size());
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
struct MipSlice {
    texture: allocation::Texture,
    mip: u32,
    layer: u32,
}

impl MipSlice {
    fn at_layer(&self, offset: u32) -> Self {
        Self {
            layer: self.layer + offset,
            ..self.clone()
        }
    }

    fn view(&self) -> wgpu::TextureView {
        let volume = self.texture.dimension() == wgpu::TextureDimension::D3;
        self.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(if volume {
                wgpu::TextureViewDimension::D3
            } else {
                wgpu::TextureViewDimension::D2
            }),
            base_mip_level: self.mip,
            mip_level_count: Some(1),
            base_array_layer: self.layer,
            array_layer_count: (!volume).then_some(1),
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

    fn renderable(
        &self,
        device: &crate::WebGlDevice,
        [width, height]: [u32; 2],
    ) -> Result<Self, WebGlError> {
        if self
            .texture
            .usage()
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return Ok(self.clone());
        }
        let texture = allocation::texture(
            device,
            &wgpu::TextureDescriptor {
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
            },
        )?;
        Ok(Self {
            texture,
            mip: 0,
            layer: 0,
        })
    }
}

fn mip_pipeline(
    device: &crate::WebGlDevice,
    format: wgpu::TextureFormat,
    volume: bool,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("WebGL mipmap reduction"),
        source: wgpu::ShaderSource::Wgsl(
            r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;

@group(0) @binding(2) var volume: texture_3d<f32>;

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) slice: u32,
}

@vertex fn vertex(@builtin(vertex_index) index: u32, @builtin(instance_index) slice: u32) -> VertexOut {
    let uv = array<vec2f, 3>(vec2f(0, 0), vec2f(2, 0), vec2f(0, 2))[index];
    return VertexOut(vec4f(uv.x * 2 - 1, 1 - uv.y * 2, 0, 1), uv, slice);
}

@fragment fn fragment(in: VertexOut) -> @location(0) vec4f {
    return textureSampleLevel(source, linear, in.uv, 0);
}

@fragment fn fragment3d(in: VertexOut) -> @location(0) vec4f {
    let depth = max(1u, textureDimensions(volume, 0).z / 2u);
    let z = (f32(in.slice) + 0.5) / f32(depth);
    return textureSampleLevel(volume, linear, vec3f(in.uv, z), 0);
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
            entry_point: Some(if volume { "fragment3d" } else { "fragment" }),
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
