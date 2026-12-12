// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! The WebGL dispatch boundary. These are WebIDL-converted values, not a
//! renderer API: enumerants are raw and validation belongs to the context.

mod blend;
mod color_buffers;
mod compressed;
mod context;
mod feedback;
mod objects;
mod pixels;
mod query;
mod renderbuffer;
mod reply;
mod uniform_blocks;
pub use blend::BlendCommand;
pub use color_buffers::{ClearBufferValue, ColorBufferCommand};
pub use compressed::{BlockSource, ClientBytes, CompressedTextureCommand};
pub use context::{ContextAttributes, ContextRequest, PowerPreference, Profile};
pub use feedback::TransformFeedbackCommand;
pub use objects::{
    BufferData, ObjectId, ObjectKind, SamplerCommand, UniformList, VertexAttribIntegerCommand,
};
pub use pixels::{PixelArrayKind, PixelSource, ReadDestination};
pub use query::QueryCommand;
pub use renderbuffer::RenderbufferCommand;
pub use reply::{Reply, UniformValue};
pub use uniform_blocks::UniformBlockCommand;

/// Plain declarations used by the host's separately versioned worker codec.
#[doc(hidden)]
pub const WIRE_DECLARATIONS: &[&str] = &[
    include_str!("lib.rs"),
    include_str!("blend.rs"),
    include_str!("color_buffers.rs"),
    include_str!("compressed.rs"),
    include_str!("context.rs"),
    include_str!("feedback.rs"),
    include_str!("objects.rs"),
    include_str!("pixels.rs"),
    include_str!("query.rs"),
    include_str!("renderbuffer.rs"),
    include_str!("reply.rs"),
    include_str!("uniform_blocks.rs"),
];

#[derive(Debug, PartialEq)]
pub enum Command {
    DrawingBufferInfo,
    /// The default drawing buffer in DOM row order, independent of FBO bindings.
    SnapshotCanvas,
    /// Host-only: hand the drawing buffer to a transferred canvas placeholder.
    PresentCanvas,
    Resize { width: u32, height: u32 },
    GetContextAttributes,
    GetParameter(u32),
    GetSupportedExtensions,
    GetExtension(String),
    CompressedTexture(CompressedTextureCommand),
    GenerateMipmap(u32),
    BufferSubData {
        target: u32,
        offset: i64,
        source: ClientBytes,
    },
    CopyBufferSubData {
        read_target: u32,
        write_target: u32,
        read_offset: i64,
        write_offset: i64,
        size: i64,
    },
    GetError,
    IsContextLost,
    Flush,
    Finish,
    FenceSync {
        condition: u32,
        flags: u32,
    },
    ClientWaitSync {
        sync: ObjectId,
        flags: u32,
        timeout: u64,
    },
    WaitSync {
        sync: ObjectId,
        flags: u32,
        timeout: i64,
    },
    GetSyncParameter {
        sync: ObjectId,
        pname: u32,
    },
    /// Publish native fence and query completions between tasks (host only).
    /// Replies with whether more completions are still pending.
    PublishCompletions,
    Query(QueryCommand),
    UniformBlock(UniformBlockCommand),
    Delete {
        kind: ObjectKind,
        object: ObjectId,
    },
    IsObject {
        kind: ObjectKind,
        object: ObjectId,
    },
    ClearColor([f32; 4]),
    ClearDepth(f32),
    DepthFunc(u32),
    DepthMask(bool),
    DepthRange([f32; 2]),
    Clear(u32),
    ColorBuffers(ColorBufferCommand),
    ClearStencil(i32),
    StencilMask(u32),
    StencilMaskSeparate {
        face: u32,
        mask: u32,
    },
    StencilFunc {
        func: u32,
        reference: i32,
        mask: u32,
    },
    StencilFuncSeparate {
        face: u32,
        func: u32,
        reference: i32,
        mask: u32,
    },
    StencilOp {
        fail: u32,
        depth_fail: u32,
        pass: u32,
    },
    StencilOpSeparate {
        face: u32,
        fail: u32,
        depth_fail: u32,
        pass: u32,
    },
    Enable(u32),
    SampleCoverage { value: f32, invert: bool },
    Disable(u32),
    IsEnabled(u32),
    BlendFunc {
        src: u32,
        dst: u32,
    },
    Blend(BlendCommand),
    CullFace(u32),
    FrontFace(u32),
    LineWidth(f32),
    ColorMask([bool; 4]),
    Viewport {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Scissor {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    CreateBuffer,
    BindBuffer {
        target: u32,
        buffer: ObjectId,
    },
    BufferData {
        target: u32,
        data: BufferData,
        usage: u32,
    },
    GetBufferParameter {
        target: u32,
        pname: u32,
    },
    GetBufferSubData {
        target: u32,
        offset: i64,
        size: u64,
    },
    TransformFeedback(TransformFeedbackCommand),
    CreateShader(u32),
    ShaderSource {
        shader: ObjectId,
        source: String,
    },
    CompileShader(ObjectId),
    GetShaderParameter {
        shader: ObjectId,
        pname: u32,
    },
    GetShaderInfoLog(ObjectId),
    GetShaderSource(ObjectId),
    GetShaderPrecisionFormat([u32; 2]),
    CreateProgram,
    AttachShader {
        program: ObjectId,
        shader: ObjectId,
    },
    DetachShader {
        program: ObjectId,
        shader: ObjectId,
    },
    GetAttachedShaders(ObjectId),
    LinkProgram(ObjectId),
    GetProgramParameter {
        program: ObjectId,
        pname: u32,
    },
    GetProgramInfoLog(ObjectId),
    GetActiveAttrib {
        program: ObjectId,
        index: u32,
    },
    GetActiveUniform {
        program: ObjectId,
        index: u32,
    },
    GetFragDataLocation {
        program: ObjectId,
        name: String,
    },
    BindAttribLocation {
        program: ObjectId,
        index: u32,
        name: String,
    },
    UseProgram(ObjectId),
    GetAttribLocation {
        program: ObjectId,
        name: String,
    },
    GetUniformLocation {
        program: ObjectId,
        name: String,
    },
    GetUniform {
        program: ObjectId,
        location: ObjectId,
    },
    EnableVertexAttribArray(u32),
    VertexAttribInteger(VertexAttribIntegerCommand),
    DisableVertexAttribArray(u32),
    VertexAttrib {
        index: u32,
        values: [f32; 4],
    },
    VertexAttribList {
        index: u32,
        width: u32,
        values: Vec<f32>,
    },
    GetVertexAttrib {
        index: u32,
        pname: u32,
    },
    GetVertexAttribOffset {
        index: u32,
        pname: u32,
    },
    CreateVertexArray,
    BindVertexArray(ObjectId),
    VertexAttribDivisor {
        index: u32,
        divisor: u32,
    },
    VertexAttribPointer {
        index: u32,
        size: i32,
        ty: u32,
        normalized: bool,
        stride: i32,
        offset: i64,
    },
    Uniform1f {
        location: ObjectId,
        value: f32,
    },
    Uniform2f {
        location: ObjectId,
        values: [f32; 2],
    },
    Uniform3f {
        location: ObjectId,
        values: [f32; 3],
    },
    Uniform4f {
        location: ObjectId,
        values: [f32; 4],
    },
    Uniform1fv {
        location: ObjectId,
        data: UniformList<f32>,
    },
    Uniform2fv {
        location: ObjectId,
        data: UniformList<f32>,
    },
    Uniform3fv {
        location: ObjectId,
        data: UniformList<f32>,
    },
    Uniform4fv {
        location: ObjectId,
        data: UniformList<f32>,
    },
    UniformMatrix2fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix3fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix4fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix2x3fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix2x4fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix3x2fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix3x4fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix4x2fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    UniformMatrix4x3fv {
        location: ObjectId,
        transpose: bool,
        data: UniformList<f32>,
    },
    Uniform1i {
        location: ObjectId,
        value: i32,
    },
    Uniform2i {
        location: ObjectId,
        values: [i32; 2],
    },
    Uniform3i {
        location: ObjectId,
        values: [i32; 3],
    },
    Uniform4i {
        location: ObjectId,
        values: [i32; 4],
    },
    Uniform1iv {
        location: ObjectId,
        data: UniformList<i32>,
    },
    Uniform2iv {
        location: ObjectId,
        data: UniformList<i32>,
    },
    Uniform3iv {
        location: ObjectId,
        data: UniformList<i32>,
    },
    Uniform4iv {
        location: ObjectId,
        data: UniformList<i32>,
    },
    Uniform1ui {
        location: ObjectId,
        value: u32,
    },
    Uniform2ui {
        location: ObjectId,
        values: [u32; 2],
    },
    Uniform3ui {
        location: ObjectId,
        values: [u32; 3],
    },
    Uniform4ui {
        location: ObjectId,
        values: [u32; 4],
    },
    Uniform1uiv {
        location: ObjectId,
        data: UniformList<u32>,
    },
    Uniform2uiv {
        location: ObjectId,
        data: UniformList<u32>,
    },
    Uniform3uiv {
        location: ObjectId,
        data: UniformList<u32>,
    },
    Uniform4uiv {
        location: ObjectId,
        data: UniformList<u32>,
    },
    CreateFramebuffer,
    BindFramebuffer {
        target: u32,
        framebuffer: ObjectId,
    },
    CheckFramebufferStatus(u32),
    Renderbuffer(RenderbufferCommand),
    FramebufferTexture2D {
        target: u32,
        attachment: u32,
        texture_target: u32,
        texture: ObjectId,
        level: i32,
    },
    FramebufferTextureLayer {
        target: u32,
        attachment: u32,
        texture: ObjectId,
        level: i32,
        layer: i32,
    },
    CreateTexture,
    BindTexture {
        target: u32,
        texture: ObjectId,
    },
    ActiveTexture(u32),
    PixelStorei {
        pname: u32,
        value: i32,
    },
    TexImage2D {
        target: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        border: i32,
        format: u32,
        ty: u32,
        pixels: Option<PixelSource>,
    },
    TexSubImage2D {
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        pixels: Option<PixelSource>,
    },
    TexStorage2D {
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
    },
    GetTexParameter {
        target: u32,
        pname: u32,
    },
    SetTexParameter {
        target: u32,
        pname: u32,
        value: f64,
    },
    CopyTexImage2D {
        target: u32,
        level: i32,
        internal_format: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        border: i32,
    },
    CopyTexSubImage2D {
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    TexImage3D {
        target: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        depth: i32,
        border: i32,
        format: u32,
        ty: u32,
        pixels: Option<PixelSource>,
    },
    TexSubImage3D {
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        width: i32,
        height: i32,
        depth: i32,
        format: u32,
        ty: u32,
        pixels: Option<PixelSource>,
    },
    TexStorage3D {
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        depth: i32,
    },
    CopyTexSubImage3D {
        target: u32,
        level: i32,
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    DrawArrays {
        mode: u32,
        first: i32,
        count: i32,
    },
    DrawArraysInstanced {
        mode: u32,
        first: i32,
        count: i32,
        instances: i32,
    },
    DrawElements {
        mode: u32,
        count: i32,
        ty: u32,
        offset: i64,
    },
    DrawElementsInstanced {
        mode: u32,
        count: i32,
        ty: u32,
        offset: i64,
        instances: i32,
    },
    ReadPixels {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        destination: ReadDestination,
    },
    Hint([u32; 2]),
    PolygonOffset([f32; 2]),
    /// Final command for this backing context. The host retires its slot;
    /// restoration uses a fresh handler with the original creation attributes.
    LoseContext,
    Sampler(SamplerCommand),
    ValidateProgram(ObjectId),
    GetTranslatedShaderSource(ObjectId),
    PolygonOffsetClamp([f32; 3]),
    PolygonMode([u32; 2]),
}
