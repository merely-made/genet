/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::shader::{
    ProgramCacheKey, ProgramReflection, TranslatedProgram, UniformKind, VertexAttributeKind,
    canonical_essl_cache_key, compile_canonical_source, translate_compiled_essl_pair,
};
use crate::{WebGlCanvas, WebGlCanvasDescriptor, WebGlCanvasError};
use std::collections::{BTreeMap, HashMap};
use webgl_api::{ContextAttributes, ObjectId, ObjectKind, Profile};

const MAX_VERTEX_ATTRIBS: usize = 16;
const MAX_TEXTURE_IMAGE_UNITS: usize = 8;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlBufferId(u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlTextureId(u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlFramebufferId(u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlRenderbufferId(u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlShaderId(u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlProgramId(u64);

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct WebGlUniformLocation {
    program: WebGlProgramId,
    slot: UniformSlot,
}

/// What the WebGL `getUniformLocation` call resolved to: an
/// index into either the program's Block-uniform list (for
/// `vec_n` / `mat_n` / scalars) or its sampler list (for
/// `sampler2D` / `samplerCube`). Setters dispatch on this tag
/// to write into the right CPU mirror.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
enum UniformSlot {
    /// `program.reflection.uniforms[index]`.
    BlockMember { index: u32, element: u32 },
    /// `program.reflection.samplers[index]`.
    Sampler { index: u32 },
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(u32)]
pub enum WebGlError {
    NoError = 0,
    InvalidEnum = 0x0500,
    InvalidValue = 0x0501,
    InvalidOperation = 0x0502,
    OutOfMemory = 0x0505,
    InvalidFramebufferOperation = 0x0506,
    ContextLostWebgl = 0x9242,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BufferTarget {
    ArrayBuffer,
    ElementArrayBuffer,
    PixelUnpackBuffer,
    PixelPackBuffer,
    TransformFeedbackBuffer,
    UniformBuffer,
    CopyReadBuffer,
    CopyWriteBuffer,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BufferUsage {
    StaticDraw,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PrimitiveMode {
    Points,
    Lines,
    LineLoop,
    LineStrip,
    Triangles,
    TriangleStrip,
    TriangleFan,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum IndexType {
    UnsignedByte,
    UnsignedShort,
    UnsignedInt,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ShaderStage {
    Vertex,
    Fragment,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum WebGlFramebufferStatus {
    Complete,
    IncompleteMissingAttachment,
    IncompleteAttachment,
    IncompleteDimensions,
    IncompleteMultisample,
    Unsupported,
}

/// One face of a cube-map texture. Matches the WebGL
/// `TEXTURE_CUBE_MAP_POSITIVE_X` / ... `NEGATIVE_Z` set; the
/// numeric mapping is the wgpu layer index (0..6) the face
/// occupies inside a cube `wgpu::Texture`.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum CubeFace {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

impl CubeFace {
    pub(super) fn layer(self) -> u32 {
        match self {
            Self::PositiveX => 0,
            Self::NegativeX => 1,
            Self::PositiveY => 2,
            Self::NegativeY => 3,
            Self::PositiveZ => 4,
            Self::NegativeZ => 5,
        }
    }
}

/// WebGL `gl.depthFunc` comparison. Determines which incoming
/// fragments survive the depth test against the existing depth
/// buffer value.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
#[repr(u32)]
pub enum DepthFunc {
    Never = 0x0200,
    Less,
    Equal,
    LessOrEqual,
    Greater,
    NotEqual,
    GreaterOrEqual,
    Always,
}

impl DepthFunc {
    pub(super) fn to_wgpu(self) -> wgpu::CompareFunction {
        match self {
            Self::Never => wgpu::CompareFunction::Never,
            Self::Less => wgpu::CompareFunction::Less,
            Self::Equal => wgpu::CompareFunction::Equal,
            Self::LessOrEqual => wgpu::CompareFunction::LessEqual,
            Self::Greater => wgpu::CompareFunction::Greater,
            Self::NotEqual => wgpu::CompareFunction::NotEqual,
            Self::GreaterOrEqual => wgpu::CompareFunction::GreaterEqual,
            Self::Always => wgpu::CompareFunction::Always,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct WebGlContextAttributes {
    pub alpha: bool,
    pub depth: bool,
    pub stencil: bool,
    pub antialias: bool,
    pub premultiplied_alpha: bool,
    pub preserve_drawing_buffer: bool,
}

impl Default for WebGlContextAttributes {
    fn default() -> Self {
        Self {
            alpha: true,
            depth: false,
            stencil: false,
            antialias: false,
            premultiplied_alpha: true,
            preserve_drawing_buffer: false,
        }
    }
}

struct BufferObject {
    buffer: wgpu::Buffer,
    byte_len: u64,
    usage: u32,
    /// Initial contents. A size-only allocation reads as zero without a CPU copy.
    bytes: Option<Vec<u8>>,
    gpu_written: bool,
}

struct TextureObject {
    gpu: Option<TextureGpu>,
    row: formats::FormatRow,
    kind: TextureKind,
    size: (u32, u32),
    depth_or_layers: u32,
    renderable: bool,
    immutable_levels: u32,
}

struct TextureGpu {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
enum TextureKind {
    Texture2D,
    TextureCube,
    Texture3D,
    Texture2DArray,
}

use framebuffers::FramebufferObject;
use renderbuffers::RenderbufferObject;

struct ShaderObject {
    stage: ShaderStage,
    source: String,
    source_revision: u64,
    compiled: Option<webgl_essl::CompiledShader>,
    compiled_revision: Option<u64>,
    compile_status: bool,
    info_log: String,
}

struct PipelineObject {
    pipeline: wgpu::RenderPipeline,
    /// Single bind-group layout for `@group(0)` — covers the
    /// uniform Block buffer (if any) plus every sampler. `None`
    /// when the shader pair declares no uniforms and no
    /// samplers.
    group_zero_layout: Option<wgpu::BindGroupLayout>,
}

#[derive(Debug, Clone, Eq, Hash, PartialEq)]
struct AttributeBufferLayout {
    attributes: Vec<wgpu::VertexAttribute>,
    stride: u64,
    per_instance: bool,
}

#[derive(Debug, Clone, Eq, Hash, PartialEq)]
struct VertexPipelineKey {
    color_targets: Vec<Option<wgpu::ColorTargetState>>,
    multisample: wgpu::MultisampleState,
    image_rows: bool,
    fragment_window_height: Option<u32>,
    depth_range: Option<[u32; 2]>,
    filterable_samplers: Vec<bool>,
    topology: wgpu::PrimitiveTopology,
    strip_index_format: Option<wgpu::IndexFormat>,
    /// Physical slots, including the location and byte offset of every
    /// column. Buffer identities and current attribute values are draw data.
    attribute_layouts: Vec<AttributeBufferLayout>,
    depth_stencil: Option<wgpu::DepthStencilState>,
    fragment_depth_attached: bool,
    front_face: wgpu::FrontFace,
    cull_face: Option<wgpu::Face>,
}

struct ProgramObject {
    link_revision: u64,
    attached_vertex_shader: Option<WebGlShaderId>,
    attached_fragment_shader: Option<WebGlShaderId>,
    requested_attribute_locations: HashMap<String, u32>,
    /// API locations in the same order as the translated shader inputs.
    attribute_locations: Vec<Option<u32>>,
    translated: Option<TranslatedProgram>,
    reflection: Option<ProgramReflection>,
    pipelines: HashMap<VertexPipelineKey, PipelineObject>,
    feedback: feedback::ProgramFeedback,
    /// CPU mirror of the uniform Block buffer. Sized to the
    /// program's `uniform_block_size`. Mutated by `uniformXXX`
    /// setters at the offsets the reflection records; uploaded
    /// to the GPU on each draw.
    uniform_block_bytes: Vec<u8>,
    uniform_block_bindings: Vec<u32>,
    /// Per-sampler texture-unit assignments set via
    /// `uniform1i` on the sampler's location. Indexed by
    /// sampler member index.
    sampler_texture_units: Vec<Option<u32>>,
    link_status: bool,
    validate_status: bool,
    info_log: String,
}

pub struct WebGlContext {
    canvas: WebGlCanvas,
    profile: Profile,
    context_options: ContextAttributes,
    clear_color: [f32; 4],
    dither_enabled: bool,
    line_width: f32,
    blend: blend::BlendState,
    cull_enabled: bool,
    cull_face: Option<wgpu::Face>,
    front_face: wgpu::FrontFace,
    buffers: HashMap<WebGlBufferId, BufferObject>,
    buffer_types: HashMap<WebGlBufferId, BufferTarget>,
    textures: HashMap<WebGlTextureId, TextureObject>,
    texture_targets: HashMap<WebGlTextureId, TextureKind>,
    texture_sampling: HashMap<WebGlTextureId, samplers::TextureSampling>,
    /// Additional mutable 2D levels and all mutable cube faces are independent GL images.
    texture_levels: HashMap<WebGlTextureId, HashMap<texture_images::ImageAddress, TextureObject>>,
    incomplete_textures: HashMap<webgl_essl::ast::SamplerType, wgpu::TextureView>,
    framebuffers: HashMap<WebGlFramebufferId, FramebufferObject>,
    default_framebuffer_buffers: framebuffers::BufferSelection,
    renderbuffers: HashMap<WebGlRenderbufferId, RenderbufferObject>,
    shaders: HashMap<WebGlShaderId, ShaderObject>,
    programs: HashMap<WebGlProgramId, ProgramObject>,
    translated_programs: HashMap<ProgramCacheKey, TranslatedProgram>,
    default_vertex_array: vertex_arrays::VertexArrayState,
    vertex_arrays: HashMap<ObjectId, vertex_arrays::VertexArrayState>,
    // Handle IDs follow submission order. An existing sync missing from
    // this map has already published completion.
    pending_syncs: BTreeMap<u64, wgpu::SubmissionIndex>,
    pending_uploads: bool,
    finished: bool,
    readback: Option<readback::DrawingBufferRead>,
    feedback: feedback::FeedbackState,
    uniform_buffers: uniform_buffers::UniformBuffers,
    queries: queries::QueryState,
    extensions: extensions::ExtensionState,
    hints: hints::Hints,
    bound_vertex_array: Option<ObjectId>,
    generic_attribs: [vertex_arrays::GenericVertexAttrib; MAX_VERTEX_ATTRIBS],
    bound_array_buffer: Option<WebGlBufferId>,
    bound_pixel_unpack_buffer: Option<WebGlBufferId>,
    bound_pixel_pack_buffer: Option<WebGlBufferId>,
    bound_texture_2d_units: [Option<WebGlTextureId>; MAX_TEXTURE_IMAGE_UNITS],
    bound_texture_cube_units: [Option<WebGlTextureId>; MAX_TEXTURE_IMAGE_UNITS],
    bound_texture_3d_units: [Option<WebGlTextureId>; MAX_TEXTURE_IMAGE_UNITS],
    bound_texture_array_units: [Option<WebGlTextureId>; MAX_TEXTURE_IMAGE_UNITS],
    active_texture_unit: u32,
    sampler_objects: HashMap<ObjectId, samplers::TextureSampling>,
    bound_samplers: [Option<ObjectId>; MAX_TEXTURE_IMAGE_UNITS],
    unpack_alignment: u32,
    unpack_row_length: u32,
    unpack_skip_pixels: u32,
    unpack_skip_rows: u32,
    unpack_image_height: u32,
    unpack_skip_images: u32,
    pack_alignment: u32,
    pack_layout: readback::PackLayout,
    unpack_flip_y: bool,
    unpack_premultiply_alpha: bool,
    unpack_color_conversion: i32,
    bound_framebuffer: Option<WebGlFramebufferId>,
    read_framebuffer: Option<WebGlFramebufferId>,
    bound_renderbuffer: Option<WebGlRenderbufferId>,
    current_program: Option<WebGlProgramId>,
    next_object_id: u64,
    objects: HashMap<ObjectId, ObjectKind>,
    retired_objects: Vec<(ObjectId, ObjectKind)>,
    uniform_locations: HashMap<ObjectId, (WebGlUniformLocation, u64)>,
    viewport: [i32; 4],
    scissor_box: [i32; 4],
    scissor_test_enabled: bool,
    depth: depth::DepthState,
    stencil: stencil::Stencil,
    sample_coverage: multisample::SampleCoverage,
    /// `gl.colorMask` per-channel write enable (R, G, B, A). Default all
    /// true. Affects both `drawArrays`/`drawElements` (via the pipeline's
    /// color `write_mask`) and `clear` (a fully-masked clear short-circuits;
    /// a partial mask is emulated with a full-viewport quad so unmasked
    /// channels are preserved, since wgpu's `LoadOp::Clear` ignores masks).
    color_mask: [bool; 4],
    pending_error: WebGlError,
    lost: bool,
}

/// Translate a `gl.colorMask` (R, G, B, A) into wgpu's per-channel
/// `ColorWrites` for a pipeline's color target.
pub(super) fn color_writes_from_mask(mask: [bool; 4]) -> wgpu::ColorWrites {
    let mut writes = wgpu::ColorWrites::empty();
    if mask[0] {
        writes |= wgpu::ColorWrites::RED;
    }
    if mask[1] {
        writes |= wgpu::ColorWrites::GREEN;
    }
    if mask[2] {
        writes |= wgpu::ColorWrites::BLUE;
    }
    if mask[3] {
        writes |= wgpu::ColorWrites::ALPHA;
    }
    writes
}

mod buffer_read;
mod clear;
mod blend;
mod depth;
mod dispatch;
mod draw;
pub(super) mod extensions;
mod feedback;
mod feedback_draw;
mod feedback_gpu;
mod formats;
mod framebuffers;
mod hints;
mod lifetime;
mod multisample;
mod objects;
mod parameters;
mod pipeline;
mod programs;
mod presentation;
mod queries;
mod readback;
mod renderbuffers;
mod samplers;
mod shader_limits;
mod state;
mod stencil;
mod sync;
mod texture_images;
mod uniform_buffers;
mod uniforms;
mod vertex_arrays;
use vertex_arrays::VertexAttribState;
mod vertex_inputs;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_framebuffer;
#[cfg(test)]
mod tests_index_texture;
#[cfg(test)]
mod tests_queries;
#[cfg(test)]
mod tests_renderbuffers;
#[cfg(test)]
mod tests_variants;
#[cfg(test)]
mod tests_widened;

impl WebGlContext {
    pub fn from_canvas(canvas: WebGlCanvas) -> Self {
        Self::from_canvas_with_attributes(canvas, WebGlContextAttributes::default())
    }

    pub fn from_canvas_with_attributes(
        canvas: WebGlCanvas,
        attributes: WebGlContextAttributes,
    ) -> Self {
        let (width, height) = canvas.texture().size;
        Self {
            canvas,
            profile: Profile::WebGl1,
            context_options: ContextAttributes {
                alpha: attributes.alpha,
                depth: attributes.depth,
                stencil: attributes.stencil,
                antialias: attributes.antialias,
                premultiplied_alpha: attributes.premultiplied_alpha,
                preserve_drawing_buffer: attributes.preserve_drawing_buffer,
                ..ContextAttributes::default()
            },
            clear_color: [0.0; 4],
            dither_enabled: true,
            line_width: 1.0,
            blend: blend::BlendState::default(),
            cull_enabled: false,
            cull_face: Some(wgpu::Face::Back),
            front_face: wgpu::FrontFace::Ccw,
            buffers: HashMap::new(),
            buffer_types: HashMap::new(),
            textures: HashMap::new(),
            texture_targets: HashMap::new(),
            texture_sampling: HashMap::new(),
            texture_levels: HashMap::new(),
            incomplete_textures: HashMap::new(),
            framebuffers: HashMap::new(),
            default_framebuffer_buffers: framebuffers::BufferSelection::default(),
            renderbuffers: HashMap::new(),
            shaders: HashMap::new(),
            programs: HashMap::new(),
            translated_programs: HashMap::new(),
            default_vertex_array: vertex_arrays::VertexArrayState::default(),
            vertex_arrays: HashMap::new(),
            pending_syncs: BTreeMap::new(),
            pending_uploads: false,
            finished: false,
            readback: None,
            feedback: feedback::FeedbackState::default(),
            queries: queries::QueryState::default(),
            extensions: extensions::ExtensionState::default(),
            hints: hints::Hints::default(),
            bound_vertex_array: None,
            generic_attribs: [vertex_arrays::GenericVertexAttrib::default(); MAX_VERTEX_ATTRIBS],
            bound_array_buffer: None,
            bound_pixel_unpack_buffer: None,
            bound_pixel_pack_buffer: None,
            uniform_buffers: uniform_buffers::UniformBuffers::default(),
            bound_texture_2d_units: [None; MAX_TEXTURE_IMAGE_UNITS],
            bound_texture_cube_units: [None; MAX_TEXTURE_IMAGE_UNITS],
            bound_texture_3d_units: [None; MAX_TEXTURE_IMAGE_UNITS],
            bound_texture_array_units: [None; MAX_TEXTURE_IMAGE_UNITS],
            active_texture_unit: 0,
            sampler_objects: HashMap::new(),
            bound_samplers: [None; MAX_TEXTURE_IMAGE_UNITS],
            unpack_alignment: 4,
            unpack_row_length: 0,
            unpack_skip_pixels: 0,
            unpack_skip_rows: 0,
            unpack_image_height: 0,
            unpack_skip_images: 0,
            pack_alignment: 4,
            pack_layout: readback::PackLayout::default(),
            unpack_flip_y: false,
            unpack_premultiply_alpha: false,
            unpack_color_conversion: 0x9244,
            bound_framebuffer: None,
            read_framebuffer: None,
            bound_renderbuffer: None,
            current_program: None,
            next_object_id: 1,
            objects: HashMap::new(),
            retired_objects: Vec::new(),
            uniform_locations: HashMap::new(),
            viewport: [0, 0, width as i32, height as i32],
            scissor_box: [0, 0, width as i32, height as i32],
            scissor_test_enabled: false,
            depth: depth::DepthState::default(),
            stencil: stencil::Stencil::default(),
            sample_coverage: multisample::SampleCoverage::default(),
            color_mask: [true; 4],
            pending_error: WebGlError::NoError,
            lost: false,
        }
    }

    pub fn from_wgpu_handles(
        device: wgpu::Device,
        queue: wgpu::Queue,
        descriptor: WebGlCanvasDescriptor,
    ) -> Result<Self, WebGlCanvasError> {
        Ok(Self::from_canvas(WebGlCanvas::from_wgpu_handles(
            device, queue, descriptor,
        )?))
    }

    pub fn canvas(&self) -> &WebGlCanvas {
        &self.canvas
    }

    pub fn context_attributes(&self) -> WebGlContextAttributes {
        let options = self.context_options;
        WebGlContextAttributes {
            alpha: options.alpha,
            depth: options.depth,
            stencil: options.stencil,
            antialias: options.antialias,
            premultiplied_alpha: options.premultiplied_alpha,
            preserve_drawing_buffer: options.preserve_drawing_buffer,
        }
    }

    pub fn texture(&self) -> &crate::WebGlCanvasTexture {
        self.canvas.texture()
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), WebGlCanvasError> {
        if self.lost {
            self.record_error(WebGlError::ContextLostWebgl);
            return Ok(());
        }
        let previous_height = self.canvas.output.size.1;
        self.canvas.resize(width, height)?;
        self.invalidate_fragment_window_pipelines(previous_height);
        self.initialize_drawing_buffer();
        self.readback = None;
        self.finished = false;
        // Drawing-buffer storage changes, but viewport and scissor are GL
        // state and keep their caller-established values.
        Ok(())
    }
}
