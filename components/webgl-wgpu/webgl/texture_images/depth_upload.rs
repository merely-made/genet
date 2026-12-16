// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl WebGlContext {
    pub(super) fn write_image_pixels(
        &self,
        row: FormatRow,
        texture: &wgpu::Texture,
        [level, layer]: [u32; 2],
        region: Region,
        bytes: &[u8],
    ) -> Result<(), WebGlError> {
        if region.size.contains(&0) {
            return Ok(());
        }
        if !row.is_depth() {
            write_region(&self.canvas.queue, texture, level, layer, region, bytes);
            return Ok(());
        }
        let source = stage_depth_words(row, bytes)?;
        let device = &self.canvas.device;
        let staging = allocation::texture(
            device,
            &wgpu::TextureDescriptor {
                label: Some("WebGL unpacked depth and stencil data"),
                size: wgpu::Extent3d {
                    width: region.size[0],
                    height: region.size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg32Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
        )?;
        write_region(
            &self.canvas.queue,
            &staging,
            0,
            0,
            Region {
                offset: [0, 0],
                size: region.size,
            },
            &source,
        );
        let staging = staging.create_view(&Default::default());
        let target = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_mip_level: level,
            mip_level_count: Some(1),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let format = texture.format();
        let upload = DepthUpload::new(device);
        let depth = upload.pipeline(device, format, UploadPass::Depth);
        let depth_group = upload.bind(device, &staging, region.offset, 0)?;
        let stencil = if format.has_stencil_aspect() {
            // Native APIs do not permit arbitrary packed buffer-to-depth
            // transfers. Clear this rectangle's stencil, then replace its
            // individual bits according to real uploaded stencil values.
            std::iter::once(0)
                .chain((0..8).map(|index| 1 << index))
                .map(|reference| {
                    let mask = if reference == 0 { 255 } else { reference };
                    Ok((
                        reference,
                        upload.pipeline(device, format, UploadPass::Stencil(mask)),
                        upload.bind(device, &staging, region.offset, reference)?,
                    ))
                })
                .collect::<Result<Vec<_>, WebGlError>>()?
        } else {
            Vec::new()
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL depth/stencil texture upload"),
        });
        {
            let operations = wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WebGL write unpacked depth/stencil aspects"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target,
                    depth_ops: Some(operations),
                    stencil_ops: format.has_stencil_aspect().then_some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(
                region.offset[0] as f32,
                region.offset[1] as f32,
                region.size[0] as f32,
                region.size[1] as f32,
                0.0,
                1.0,
            );
            pass.set_pipeline(&depth);
            pass.set_bind_group(0, &depth_group, &[]);
            pass.draw(0..3, 0..1);
            for (reference, pipeline, bind) in &stencil {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_stencil_reference(*reference);
                pass.draw(0..3, 0..1);
            }
        }
        self.canvas.queue.submit([encoder.finish()]);
        Ok(())
    }
}

fn stage_depth_words(row: FormatRow, bytes: &[u8]) -> Result<Vec<u8>, WebGlError> {
    let width = row.source_pixel_width();
    let length = (bytes.len() / width)
        .checked_mul(8)
        .ok_or(WebGlError::OutOfMemory)?;
    let mut staging = Vec::new();
    staging
        .try_reserve_exact(length)
        .map_err(|_| WebGlError::OutOfMemory)?;
    for pixel in bytes.chunks_exact(width) {
        let (depth, stencil) = match row.source_type() {
            0x1403 => (
                f32::from(u16::from_ne_bytes([pixel[0], pixel[1]])) / 65535.0,
                0,
            ),
            0x1405 => (word(pixel) as f32 / u32::MAX as f32, 0),
            0x1406 => (f32::from_bits(word(pixel)), 0),
            0x84fa => ((word(pixel) >> 8) as f32 / 16777215.0, word(pixel) & 255),
            0x8dad => (f32::from_bits(word(pixel)), word(&pixel[4..]) & 255),
            _ => return Err(WebGlError::InvalidOperation),
        };
        let depth = if depth.is_nan() {
            0.0
        } else {
            depth.clamp(0.0, 1.0)
        };
        staging.extend_from_slice(&depth.to_bits().to_ne_bytes());
        staging.extend_from_slice(&stencil.to_ne_bytes());
    }
    Ok(staging)
}

fn word(pixel: &[u8]) -> u32 {
    u32::from_ne_bytes(pixel[..4].try_into().expect("validated packed texel width"))
}

enum UploadPass {
    Depth,
    Stencil(u32),
}

struct DepthUpload {
    shader: wgpu::ShaderModule,
    bind: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
}

impl DepthUpload {
    fn new(device: &crate::WebGlDevice) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("WebGL depth/stencil upload shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("depth_upload.wgsl").into()),
        });
        let bind = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("WebGL depth/stencil upload data"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("WebGL depth/stencil upload pipeline layout"),
            bind_group_layouts: &[Some(&bind)],
            immediate_size: 0,
        });
        Self {
            shader,
            bind,
            layout,
        }
    }

    fn bind(
        &self,
        device: &crate::WebGlDevice,
        staging: &wgpu::TextureView,
        [x, y]: [u32; 2],
        reference: u32,
    ) -> Result<wgpu::BindGroup, crate::webgl::WebGlError> {
        let bytes: Vec<_> = [x, y, reference, 0]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();
        let params = crate::webgl::allocation::initialized(
            device,
            "WebGL depth/stencil write rectangle",
            &bytes,
            wgpu::BufferUsages::UNIFORM,
        )?;
        Ok(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("WebGL depth/stencil upload source and rectangle"),
            layout: &self.bind,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(staging),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params.as_entire_binding(),
                },
            ],
        }))
    }

    fn pipeline(
        &self,
        device: &crate::WebGlDevice,
        format: wgpu::TextureFormat,
        pass: UploadPass,
    ) -> wgpu::RenderPipeline {
        let (depth_write, stencil, fragment_entry) = match pass {
            UploadPass::Depth => (true, wgpu::StencilState::default(), "depth_main"),
            UploadPass::Stencil(write_mask) => {
                let replace = wgpu::StencilFaceState {
                    pass_op: wgpu::StencilOperation::Replace,
                    ..wgpu::StencilFaceState::IGNORE
                };
                (
                    false,
                    wgpu::StencilState {
                        front: replace,
                        back: replace,
                        read_mask: 0xff,
                        write_mask,
                    },
                    "stencil_main",
                )
            },
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("WebGL depth/stencil texture upload pipeline"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil,
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fragment_entry),
                compilation_options: Default::default(),
                targets: &[],
            }),
            cache: None,
            multiview_mask: None,
        })
    }
}
