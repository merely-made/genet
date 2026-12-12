// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use wgpu::{
    TextureAspect, TextureDimension, TextureFormat, TextureSampleType, TextureViewDimension,
};

use super::{BlitRect, ColorAttachment, DepthStencilImage, image_view};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Plane {
    Float,
    Signed,
    Unsigned,
    Depth,
    Stencil,
}

impl Plane {
    pub fn color(format: TextureFormat) -> Option<Self> {
        match format.sample_type(None, None)? {
            TextureSampleType::Float { .. } => Some(Self::Float),
            TextureSampleType::Sint => Some(Self::Signed),
            TextureSampleType::Uint => Some(Self::Unsigned),
            TextureSampleType::Depth => None,
        }
    }

    pub fn aspect(self) -> TextureAspect {
        match self {
            Self::Depth => TextureAspect::DepthOnly,
            Self::Stencil => TextureAspect::StencilOnly,
            _ => TextureAspect::All,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Image<'a> {
    pub texture: &'a wgpu::Texture,
    pub size: (u32, u32),
    pub level: u32,
    pub layer: u32,
    pub implicit_alpha: bool,
}

impl<'a> From<&ColorAttachment<'a>> for Image<'a> {
    fn from(image: &ColorAttachment<'a>) -> Self {
        Self {
            texture: image.texture,
            size: image.size,
            level: image.level,
            layer: image.layer,
            implicit_alpha: image.implicit_alpha,
        }
    }
}

impl<'a> From<&DepthStencilImage<'a>> for Image<'a> {
    fn from(image: &DepthStencilImage<'a>) -> Self {
        Self {
            texture: image.texture,
            size: image.size,
            level: image.level,
            layer: image.layer,
            implicit_alpha: false,
        }
    }
}

pub(super) enum Destination<'a> {
    Color(&'a ColorAttachment<'a>),
    DepthStencil(&'a DepthStencilImage<'a>),
}

impl<'a> Destination<'a> {
    pub fn image(&self) -> Image<'a> {
        match self {
            Self::Color(image) => (*image).into(),
            Self::DepthStencil(image) => (*image).into(),
        }
    }
}

pub(super) struct Transfer<'a> {
    pub source: Image<'a>,
    pub destination: Destination<'a>,
    pub plane: Plane,
    pub rect: BlitRect,
    pub linear: bool,
}

impl Transfer<'_> {
    pub fn encode(
        &self,
        device: &crate::WebGlDevice,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), crate::webgl::WebGlError> {
        let source = self.source;
        let destination = self.destination.image();
        let source_view = image_view(
            source.texture,
            source.level,
            source.layer,
            self.plane.aspect(),
        );
        let target_format = destination.texture.format();
        let volume = source.texture.dimension() == TextureDimension::D3;
        let multisampled = source.texture.sample_count() > 1;
        let pipeline = BlitPipeline::new(device, self.plane, volume, multisampled);
        let colors;
        let depth_stencil;
        let color_target;
        let aspect_target;
        let (color_attachments, depth_stencil_attachment) = match self.destination {
            Destination::Color(image) => {
                color_target = image.view();
                colors = [Some(color_target.load())];
                (&colors[..], None)
            },
            Destination::DepthStencil(image) => {
                aspect_target = image.view();
                depth_stencil = wgpu::RenderPassDepthStencilAttachment {
                    view: &aspect_target,
                    depth_ops: (self.plane == Plane::Depth).then_some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: (self.plane == Plane::Stencil).then_some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                };
                (&[][..], Some(depth_stencil))
            },
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("WebGL blit framebuffer"),
            color_attachments,
            depth_stencil_attachment,
            ..Default::default()
        });
        let [x, y, w, h] = self.rect.scissor;
        pass.set_scissor_rect(x, y, w, h);
        if self.plane == Plane::Stencil {
            // Clear and replace the eight bits individually, through real stencil
            // operations. A stencil-only blit never touches the depth plane.
            for bit in std::iter::once(0).chain((0..8).map(|index| 1 << index)) {
                let mask = if bit == 0 { 0xff } else { bit };
                pass.set_stencil_reference(bit);
                self.draw_pass(
                    device,
                    &mut pass,
                    &pipeline,
                    target_format,
                    &source_view,
                    [bit, mask],
                )?;
            }
        } else {
            self.draw_pass(
                device,
                &mut pass,
                &pipeline,
                target_format,
                &source_view,
                [0, 0],
            )?;
        }
        Ok(())
    }

    fn draw_pass(
        &self,
        device: &crate::WebGlDevice,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &BlitPipeline,
        target_format: TextureFormat,
        source_view: &wgpu::TextureView,
        [stencil_bit, stencil_mask]: [u32; 2],
    ) -> Result<(), crate::webgl::WebGlError> {
        let flags = u32::from(self.linear)
            | (u32::from(self.source.implicit_alpha || self.destination.image().implicit_alpha)
                << 1);
        let [x, y, ..] = self.rect.scissor;
        let params = [
            (x as f32).to_bits(),
            (y as f32).to_bits(),
            self.rect.source_center[0].to_bits(),
            self.rect.source_center[1].to_bits(),
            self.rect.step[0].to_bits(),
            self.rect.step[1].to_bits(),
            self.source.size.0,
            self.source.size.1,
            self.source.layer,
            flags,
            stencil_bit,
            0,
        ];
        let group = pipeline.bind(device, source_view, params)?;
        let native = pipeline.render_pipeline(device, self.plane, target_format, stencil_mask);
        pass.set_pipeline(&native);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        Ok(())
    }
}

struct BlitPipeline {
    shader: wgpu::ShaderModule,
    bindings: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
}

impl BlitPipeline {
    fn new(device: &crate::WebGlDevice, plane: Plane, volume: bool, multisampled: bool) -> Self {
        let (component, sample_type) = match plane {
            Plane::Float => ("f32", TextureSampleType::Float { filterable: false }),
            Plane::Signed => ("i32", TextureSampleType::Sint),
            Plane::Unsigned | Plane::Stencil => ("u32", TextureSampleType::Uint),
            Plane::Depth => ("f32", TextureSampleType::Depth),
        };
        let (coordinate, dim, view_dimension) = if volume {
            ("vec3(xy, blit.layer)", "3d", TextureViewDimension::D3)
        } else {
            ("xy", "2d", TextureViewDimension::D2)
        };
        let (source_type, texel_type) = match (plane, multisampled) {
            (Plane::Depth, true) => ("texture_depth_multisampled_2d".to_owned(), "f32".to_owned()),
            (Plane::Depth, false) => ("texture_depth_2d".to_owned(), "f32".to_owned()),
            (_, true) => (
                format!("texture_multisampled_2d<{component}>"),
                format!("vec4<{component}>"),
            ),
            (_, false) => (format!("texture_{dim}<{component}>"), format!("vec4<{component}>")),
        };
        let texel = if multisampled && plane == Plane::Float {
            // The texture view decodes sRGB samples before averaging.
            AVERAGE_SAMPLES.to_owned()
        } else {
            // A real source sample is valid for stencil and depth resolves
            // (depth must be within the source samples' range).
            format!("return textureLoad(source, {coordinate}, 0);")
        };
        let shader_source = include_str!("blit.wgsl")
            .replace("SOURCE_TYPE", &source_type)
            .replace("TEXEL_TYPE", &texel_type)
            .replace("LOAD_TEXEL", &texel);
        let fragment = match plane {
            Plane::Float => FLOAT_FRAGMENT.to_owned(),
            Plane::Signed | Plane::Unsigned => INTEGER_FRAGMENT.replace("COMPONENT", component),
            Plane::Depth => DEPTH_FRAGMENT.to_owned(),
            Plane::Stencil => STENCIL_FRAGMENT.to_owned(),
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("WebGL framebuffer blit shader"),
            source: wgpu::ShaderSource::Wgsl((shader_source + &fragment).into()),
        });
        let bindings = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("WebGL framebuffer blit source layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type,
                        view_dimension,
                        multisampled,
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
            label: Some("WebGL framebuffer blit layout"),
            bind_group_layouts: &[Some(&bindings)],
            immediate_size: 0,
        });
        Self {
            shader,
            bindings,
            layout,
        }
    }

    fn bind(
        &self,
        device: &crate::WebGlDevice,
        source: &wgpu::TextureView,
        params: [u32; 12],
    ) -> Result<wgpu::BindGroup, crate::webgl::WebGlError> {
        let bytes: Vec<_> = params.into_iter().flat_map(u32::to_ne_bytes).collect();
        let uniform = crate::webgl::allocation::initialized(
            device,
            "WebGL framebuffer blit rectangle",
            &bytes,
            wgpu::BufferUsages::UNIFORM,
        )?;
        Ok(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("WebGL framebuffer blit source"),
            layout: &self.bindings,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: uniform.as_entire_binding(),
                },
            ],
        }))
    }

    fn render_pipeline(
        &self,
        device: &crate::WebGlDevice,
        plane: Plane,
        format: TextureFormat,
        stencil_mask: u32,
    ) -> wgpu::RenderPipeline {
        let color = matches!(plane, Plane::Float | Plane::Signed | Plane::Unsigned);
        let replace = wgpu::StencilFaceState {
            pass_op: wgpu::StencilOperation::Replace,
            ..wgpu::StencilFaceState::IGNORE
        };
        let targets = [Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("WebGL framebuffer blit pipeline"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: (!color).then(|| wgpu::DepthStencilState {
                format,
                depth_write_enabled: format.has_depth_aspect().then_some(plane == Plane::Depth),
                depth_compare: format
                    .has_depth_aspect()
                    .then_some(wgpu::CompareFunction::Always),
                stencil: if plane == Plane::Stencil {
                    wgpu::StencilState {
                        front: replace,
                        back: replace,
                        read_mask: 0xff,
                        write_mask: stencil_mask,
                    }
                } else {
                    wgpu::StencilState::default()
                },
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fragment_main"),
                compilation_options: Default::default(),
                targets: if color { &targets } else { &[] },
            }),
            cache: None,
            multiview_mask: None,
        })
    }
}

const AVERAGE_SAMPLES: &str = r#"
    let count = textureNumSamples(source);
    var total = vec4<f32>(0.0);
    for (var sample = 0u; sample < count; sample += 1u) {
        total += textureLoad(source, xy, i32(sample));
    }
    return total / f32(count);
"#;

const FLOAT_FRAGMENT: &str = r#"
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let p = source_position(position);
    var value: vec4<f32>;
    if (blit.flags & 1u) == 0u {
        value = texel(vec2<i32>(floor(p)));
    } else {
        let center = p - vec2(0.5);
        let first = vec2<i32>(floor(center));
        let weight = fract(center);
        let top = mix(texel(first), texel(first + vec2(1, 0)), weight.x);
        let bottom = mix(texel(first + vec2(0, 1)), texel(first + vec2(1, 1)), weight.x);
        value = mix(top, bottom, weight.y);
    }
    if (blit.flags & 2u) != 0u { value.a = 1.0; }
    return value;
}
"#;

const INTEGER_FRAGMENT: &str = r#"
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<COMPONENT> {
    var value = texel(vec2<i32>(floor(source_position(position))));
    if (blit.flags & 2u) != 0u { value.a = COMPONENT(1); }
    return value;
}
"#;

const DEPTH_FRAGMENT: &str = r#"
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    return texel(vec2<i32>(floor(source_position(position))));
}
"#;

const STENCIL_FRAGMENT: &str = r#"
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) {
    if blit.stencil_bit != 0u {
        let value = texel(vec2<i32>(floor(source_position(position)))).r;
        if (value & blit.stencil_bit) == 0u { discard; }
    }
}
"#;
