// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{
    ContextAttributes, ObjectId, ObjectKind, PowerPreference, Profile, QueryCommand, UniformList,
};

mod blend;
mod color_buffers;
mod compressed;
mod feedback;
mod queries;
mod renderbuffers;
mod reply;
mod stencil;
mod sync;
mod textures;
mod uniform_blocks;
mod vertex_attributes;

pub(super) struct CreateContext;
impl<E: ScriptEngine> NativeFn<E> for CreateContext {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let request = context_request::<E>(cx, 0)?;
        match create_webgl_context::<E>(cx, request, None) {
            Some(id) => cx.make_string(&id.to_string()),
            None => Ok(cx.make_null()),
        }
    }
}

pub(super) struct RestoreContext;
impl<E: ScriptEngine> NativeFn<E> for RestoreContext {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let index = string::<E>(cx, 0)?.parse().ok();
        let request = context_request::<E>(cx, 1)?;
        let restored = index.and_then(|index| create_webgl_context::<E>(cx, request, Some(index)));
        cx.make_string(if restored.is_some() { "1" } else { "0" })
    }
}

fn context_request<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    i: usize,
) -> Result<ContextRequest, E::Error> {
    let flags = number::<E>(cx, i + 3)? as u32;
    let bit = |index: u32| flags & (1u32 << index) != 0;
    Ok(ContextRequest {
        width: number::<E>(cx, i)? as u32,
        height: number::<E>(cx, i + 1)? as u32,
        profile: if number::<E>(cx, i + 2)? == 2.0 {
            Profile::WebGl2
        } else {
            Profile::WebGl1
        },
        attributes: ContextAttributes {
            alpha: bit(0),
            depth: bit(1),
            stencil: bit(2),
            antialias: bit(3),
            premultiplied_alpha: bit(4),
            preserve_drawing_buffer: bit(5),
            fail_if_major_performance_caveat: bit(6),
            desynchronized: bit(7),
            power_preference: match string::<E>(cx, i + 4)?.as_str() {
                "low-power" => PowerPreference::LowPower,
                "high-performance" => PowerPreference::HighPerformance,
                _ => PowerPreference::Default,
            },
        },
    })
}

pub(super) struct Dispatch;
impl<E: ScriptEngine> NativeFn<E> for Dispatch {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let index = string::<E>(cx, 0)?.parse().ok();
        let command = decode::<E>(cx)?;
        let canvas_snapshot = matches!(command, Command::SnapshotCanvas);
        let parameter = matches!(
            command,
            Command::GetParameter(_)
                | Command::GetVertexAttrib { .. }
                | Command::GetTexParameter { .. }
                | Command::TransformFeedback(
                    webgl_api::TransformFeedbackCommand::IndexedParameter { .. }
                )
                | Command::Query(QueryCommand::Parameter { .. })
                | Command::Renderbuffer(webgl_api::RenderbufferCommand::InternalformatParameter { .. })
                | Command::UniformBlock(
                    webgl_api::UniformBlockCommand::Indices { .. }
                        | webgl_api::UniformBlockCommand::Parameter { .. }
                )
        );
        let reply = with_webgl_ctx::<E>(cx, index, command);
        if parameter {
            return reply::encode_parameter::<E>(cx, reply);
        }
        reply::encode::<E>(cx, reply, canvas_snapshot)
    }
}

fn string<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<String, E::Error> {
    let value = cx.arg(i);
    cx.value_to_string(&value)
}

fn number<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<f64, E::Error> {
    let value = cx.arg(i);
    cx.value_to_number(&value)
}

fn object<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<ObjectId, E::Error> {
    string::<E>(cx, i)?
        .parse()
        .map(ObjectId)
        .map_err(|_| cx.error("invalid WebGL handle"))
}

fn uniform_words<E: ScriptEngine, T>(
    cx: &mut E::CallCx<'_>,
    from_word: fn([u8; 4]) -> T,
) -> Result<UniformList<T>, E::Error> {
    let values = typed_words::<E, T>(cx, 3, from_word)?;
    uniform_list::<E, T>(cx, values, 4)
}

fn typed_words<E: ScriptEngine, T>(
    cx: &mut E::CallCx<'_>,
    index: usize,
    from_word: fn([u8; 4]) -> T,
) -> Result<Vec<T>, E::Error> {
    let view = cx.arg(index);
    let bytes = cx.copy_uint8_array(&view)?;
    let (words, remainder) = bytes.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(cx.error("invalid WebGL integer list storage"));
    }
    Ok(words.iter().copied().map(from_word).collect())
}

fn uniform_list<E: ScriptEngine, T>(
    cx: &mut E::CallCx<'_>,
    values: Vec<T>,
    range_at: usize,
) -> Result<UniformList<T>, E::Error> {
    Ok(UniformList {
        values,
        src_offset: number::<E>(cx, range_at)?
            .trunc()
            .rem_euclid(2.0f64.powi(64)) as u64,
        src_length: number::<E>(cx, range_at + 1)? as u32,
    })
}

fn decode<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Command, E::Error> {
    use Command::*;
    macro_rules! n {
        ($i:literal, $type:ty) => {
            number::<E>(cx, $i)? as $type
        };
    }
    macro_rules! id {
        ($i:literal) => {
            object::<E>(cx, $i)?
        };
    }
    let name = string::<E>(cx, 1)?;
    Ok(match name.as_str() {
        "drawingBuffer" => DrawingBufferInfo,
        "snapshotCanvas" => SnapshotCanvas,
        "resize" => Resize { width: n!(2, u32), height: n!(3, u32) },
        "getContextAttributes" => GetContextAttributes,
        "getParameter" => GetParameter(n!(2, u32)),
        "hint" => Hint([n!(2, u32), n!(3, u32)]),
        "sampleCoverage" => SampleCoverage { value: n!(2, f32), invert: n!(3, u32) != 0 },
        "getSupportedExtensions" => GetSupportedExtensions,
        "getExtension" => GetExtension(string::<E>(cx, 2)?),
        "generateMipmap" => GenerateMipmap(n!(2, u32)),
        "compressedTextureImage" | "compressedTextureSubImage" | "bufferSubData" => {
            return compressed::decode::<E>(cx, &name);
        },
        "getError" => GetError,
        "isContextLost" => IsContextLost,
        "loseContext" => LoseContext,
        "flush" => Flush,
        "finish" => Finish,
        "fenceSync" | "clientWaitSync" | "waitSync" | "getSyncParameter" => {
            return sync::decode::<E>(cx, &name);
        },
        "createTransformFeedback"
        | "bindTransformFeedback"
        | "transformFeedbackVaryings"
        | "getTransformFeedbackVarying"
        | "bindBufferBase"
        | "bindBufferRange"
        | "getIndexedParameter"
        | "beginTransformFeedback"
        | "endTransformFeedback"
        | "pauseTransformFeedback"
        | "resumeTransformFeedback"
        | "getBufferSubData"
        | "copyBufferSubData"
        | "drawArraysInstanced" => {
            return feedback::decode::<E>(cx, &name);
        },
        "createQuery" | "beginQuery" | "endQuery" | "getQuery" | "getQueryParameter" => {
            return queries::decode::<E>(cx, &name);
        },
        "getUniformIndices"
        | "getActiveUniforms"
        | "getUniformBlockIndex"
        | "getActiveUniformBlockParameter"
        | "getActiveUniformBlockName"
        | "uniformBlockBinding" => {
            return uniform_blocks::decode::<E>(cx, &name);
        },
        "clearColor" => ClearColor([n!(2, f32), n!(3, f32), n!(4, f32), n!(5, f32)]),
        "clearDepth" => ClearDepth(n!(2, f32)),
        "depthFunc" => DepthFunc(n!(2, u32)),
        "depthMask" => DepthMask(n!(2, u32) != 0),
        "depthRange" => DepthRange([n!(2, f32), n!(3, f32)]),
        "polygonOffsetClamp" => PolygonOffsetClamp([n!(2, f32), n!(3, f32), n!(4, f32)]),
        "polygonMode" => PolygonMode([n!(2, u32), n!(3, u32)]),
        "getTranslatedShaderSource" => GetTranslatedShaderSource(id!(2)),
        "polygonOffset" => PolygonOffset([n!(2, f32), n!(3, f32)]),
        "clear" => Clear(n!(2, u32)),
        "enable" => Enable(n!(2, u32)),
        "disable" => Disable(n!(2, u32)),
        "isEnabled" => IsEnabled(n!(2, u32)),
        "blendFunc" | "blendFuncSeparate" | "blendEquation" | "blendEquationSeparate" | "blendColor" => {
            return blend::decode::<E>(cx, &name);
        },
        "cullFace" => CullFace(n!(2, u32)),
        "frontFace" => FrontFace(n!(2, u32)),
        "lineWidth" => LineWidth(n!(2, f32)),
        "colorMask" => ColorMask([
            n!(2, u32) != 0,
            n!(3, u32) != 0,
            n!(4, u32) != 0,
            n!(5, u32) != 0,
        ]),
        "viewport" => Viewport {
            x: n!(2, i32),
            y: n!(3, i32),
            width: n!(4, i32),
            height: n!(5, i32),
        },
        "scissor" => Scissor {
            x: n!(2, i32),
            y: n!(3, i32),
            width: n!(4, i32),
            height: n!(5, i32),
        },
        "createBuffer" => CreateBuffer,
        "createFramebuffer" => CreateFramebuffer,
        "checkFramebufferStatus" => CheckFramebufferStatus(n!(2, u32)),
        "bindFramebuffer" => BindFramebuffer {
            target: n!(2, u32),
            framebuffer: id!(3),
        },
        "framebufferTexture2D" => FramebufferTexture2D {
            target: n!(2, u32),
            attachment: n!(3, u32),
            texture_target: n!(4, u32),
            texture: id!(5),
            level: n!(6, i32),
        },
        "framebufferTextureLayer" => FramebufferTextureLayer {
            target: n!(2, u32),
            attachment: n!(3, u32),
            texture: id!(4),
            level: n!(5, i32),
            layer: n!(6, i32),
        },
        "bindBuffer" => BindBuffer {
            target: n!(2, u32),
            buffer: id!(3),
        },
        "createShader" => CreateShader(n!(2, u32)),
        "shaderSource" => ShaderSource {
            shader: id!(2),
            source: string::<E>(cx, 3)?,
        },
        "compileShader" => CompileShader(id!(2)),
        "getShaderParameter" => GetShaderParameter {
            shader: id!(2),
            pname: n!(3, u32),
        },
        "getShaderInfoLog" => GetShaderInfoLog(id!(2)),
        "getShaderSource" => GetShaderSource(id!(2)),
        "getShaderPrecisionFormat" => GetShaderPrecisionFormat([n!(2, u32), n!(3, u32)]),
        "createProgram" => CreateProgram,
        "attachShader" => AttachShader {
            program: id!(2),
            shader: id!(3),
        },
        "detachShader" => DetachShader {
            program: id!(2),
            shader: id!(3),
        },
        "getAttachedShaders" => GetAttachedShaders(id!(2)),
        "linkProgram" => LinkProgram(id!(2)),
        "validateProgram" => ValidateProgram(id!(2)),
        "getProgramParameter" => GetProgramParameter {
            program: id!(2),
            pname: n!(3, u32),
        },
        "getProgramInfoLog" => GetProgramInfoLog(id!(2)),
        "getActiveAttrib" => GetActiveAttrib {
            program: id!(2),
            index: n!(3, u32),
        },
        "getActiveUniform" => GetActiveUniform {
            program: id!(2),
            index: n!(3, u32),
        },
        "getFragDataLocation" => GetFragDataLocation {
            program: id!(2),
            name: string::<E>(cx, 3)?,
        },
        "bindAttribLocation" => BindAttribLocation {
            program: id!(2),
            index: n!(3, u32),
            name: string::<E>(cx, 4)?,
        },
        "useProgram" => UseProgram(id!(2)),
        "getAttribLocation" => GetAttribLocation {
            program: id!(2),
            name: string::<E>(cx, 3)?,
        },
        "getUniformLocation" => GetUniformLocation {
            program: id!(2),
            name: string::<E>(cx, 3)?,
        },
        "getUniform" => GetUniform {
            program: id!(2),
            location: id!(3),
        },
        "enableVertexAttribArray" => EnableVertexAttribArray(n!(2, u32)),
        "vertexAttribIPointer" | "vertexAttribIValue" => vertex_attributes::decode::<E>(cx, &name)?,
        "disableVertexAttribArray" => DisableVertexAttribArray(n!(2, u32)),
        "vertexAttrib" => VertexAttrib {
            index: n!(2, u32),
            values: [n!(3, f32), n!(4, f32), n!(5, f32), n!(6, f32)],
        },
        "vertexAttribList" => {
            let view = cx.arg(4);
            VertexAttribList {
                index: n!(2, u32),
                width: n!(3, u32),
                values: cx.copy_float32_array(&view)?,
            }
        },
        "getVertexAttrib" => GetVertexAttrib {
            index: n!(2, u32),
            pname: n!(3, u32),
        },
        "getVertexAttribOffset" => GetVertexAttribOffset {
            index: n!(2, u32),
            pname: n!(3, u32),
        },
        "vertexAttribDivisor" => VertexAttribDivisor {
            index: n!(2, u32),
            divisor: n!(3, u32),
        },
        "createVertexArray" => CreateVertexArray,
        "bindVertexArray" => BindVertexArray(id!(2)),
        "vertexAttribPointer" => VertexAttribPointer {
            index: n!(2, u32),
            size: n!(3, i32),
            ty: n!(4, u32),
            normalized: n!(5, u32) != 0,
            stride: n!(6, i32),
            offset: n!(7, i64),
        },
        "uniform1f" => Uniform1f {
            location: id!(2),
            value: n!(3, f32),
        },
        "uniform2f" => Uniform2f {
            location: id!(2),
            values: [n!(3, f32), n!(4, f32)],
        },
        "uniform3f" => Uniform3f {
            location: id!(2),
            values: [n!(3, f32), n!(4, f32), n!(5, f32)],
        },
        "uniform4f" => Uniform4f {
            location: id!(2),
            values: [n!(3, f32), n!(4, f32), n!(5, f32), n!(6, f32)],
        },
        "uniform1i" => Uniform1i {
            location: id!(2),
            value: n!(3, i32),
        },
        "uniform2i" => Uniform2i {
            location: id!(2),
            values: [n!(3, i32), n!(4, i32)],
        },
        "uniform3i" => Uniform3i {
            location: id!(2),
            values: [n!(3, i32), n!(4, i32), n!(5, i32)],
        },
        "uniform4i" => Uniform4i {
            location: id!(2),
            values: [n!(3, i32), n!(4, i32), n!(5, i32), n!(6, i32)],
        },
        "uniform1iv" | "uniform2iv" | "uniform3iv" | "uniform4iv" => {
            let location = id!(2);
            let data = uniform_words::<E, _>(cx, i32::from_ne_bytes)?;
            match name.as_str() {
                "uniform1iv" => Uniform1iv { location, data },
                "uniform2iv" => Uniform2iv { location, data },
                "uniform3iv" => Uniform3iv { location, data },
                _ => Uniform4iv { location, data },
            }
        },
        "uniform1ui" => Uniform1ui {
            location: id!(2),
            value: n!(3, u32),
        },
        "uniform2ui" => Uniform2ui {
            location: id!(2),
            values: [n!(3, u32), n!(4, u32)],
        },
        "uniform3ui" => Uniform3ui {
            location: id!(2),
            values: [n!(3, u32), n!(4, u32), n!(5, u32)],
        },
        "uniform4ui" => Uniform4ui {
            location: id!(2),
            values: [n!(3, u32), n!(4, u32), n!(5, u32), n!(6, u32)],
        },
        "uniform1uiv" | "uniform2uiv" | "uniform3uiv" | "uniform4uiv" => {
            let location = id!(2);
            let data = uniform_words::<E, _>(cx, u32::from_ne_bytes)?;
            match name.as_str() {
                "uniform1uiv" => Uniform1uiv { location, data },
                "uniform2uiv" => Uniform2uiv { location, data },
                "uniform3uiv" => Uniform3uiv { location, data },
                _ => Uniform4uiv { location, data },
            }
        },
        "pixelStorei" => PixelStorei {
            pname: n!(2, u32),
            value: n!(3, i32),
        },
        "drawArrays" => DrawArrays {
            mode: n!(2, u32),
            first: n!(3, i32),
            count: n!(4, i32),
        },
        "drawElements" => DrawElements {
            mode: n!(2, u32),
            count: n!(3, i32),
            ty: n!(4, u32),
            offset: n!(5, i64),
        },
        "drawElementsInstanced" => DrawElementsInstanced {
            mode: n!(2, u32),
            count: n!(3, i32),
            ty: n!(4, u32),
            offset: n!(5, i64),
            instances: n!(6, i32),
        },
        "readPixels" | "drawBuffers" | "readBuffer" | "blitFramebuffer"
        | "invalidateFramebuffer" | "invalidateSubFramebuffer"
        | "clearBufferfv" | "clearBufferiv" | "clearBufferuiv" | "clearBufferfi" => {
            return color_buffers::decode::<E>(cx, &name);
        },
        "delete" | "isObject" => {
            let kind = match string::<E>(cx, 2)?.as_str() {
                "buffer" => ObjectKind::Buffer,
                "framebuffer" => ObjectKind::Framebuffer,
                "renderbuffer" => ObjectKind::Renderbuffer,
                "shader" => ObjectKind::Shader,
                "program" => ObjectKind::Program,
                "texture" => ObjectKind::Texture,
                "sampler" => ObjectKind::Sampler,
                "vertexArray" => ObjectKind::VertexArray,
                "sync" => ObjectKind::Sync,
                "transformFeedback" => ObjectKind::TransformFeedback,
                "query" => ObjectKind::Query,
                _ => return Err(cx.error("invalid WebGL object kind")),
            };
            let object = id!(3);
            if name == "delete" {
                Delete { kind, object }
            } else {
                IsObject { kind, object }
            }
        },
        "bufferData" => {
            let data = match n!(5, u32) {
                0 => {
                    let size = n!(3, f64);
                    webgl_api::BufferData::Size(if size.is_finite() { size as i64 } else { 0 })
                },
                1 => {
                    let view = cx.arg(3);
                    webgl_api::BufferData::Bytes(cx.copy_uint8_array(&view)?)
                },
                3 => webgl_api::BufferData::InvalidRange,
                _ => webgl_api::BufferData::Null,
            };
            BufferData {
                target: n!(2, u32),
                data,
                usage: n!(4, u32),
            }
        },
        "getBufferParameter" => GetBufferParameter {
            target: n!(2, u32),
            pname: n!(3, u32),
        },
        "uniform1fv" | "uniform2fv" | "uniform3fv" | "uniform4fv" => {
            let input = cx.arg(3);
            let location = id!(2);
            let values = cx.copy_float32_array(&input)?;
            let data = uniform_list::<E, _>(cx, values, 4)?;
            match name.as_str() {
                "uniform1fv" => Uniform1fv { location, data },
                "uniform2fv" => Uniform2fv { location, data },
                "uniform3fv" => Uniform3fv { location, data },
                _ => Uniform4fv { location, data },
            }
        },
        "uniformMatrix2fv" | "uniformMatrix3fv" | "uniformMatrix4fv" | "uniformMatrix2x3fv"
        | "uniformMatrix2x4fv" | "uniformMatrix3x2fv" | "uniformMatrix3x4fv"
        | "uniformMatrix4x2fv" | "uniformMatrix4x3fv" => {
            let input = cx.arg(4);
            let location = id!(2);
            let transpose = n!(3, u32) != 0;
            let values = cx.copy_float32_array(&input)?;
            let data = uniform_list::<E, _>(cx, values, 5)?;
            match name.as_str() {
                "uniformMatrix2fv" => UniformMatrix2fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix3fv" => UniformMatrix3fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix4fv" => UniformMatrix4fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix2x3fv" => UniformMatrix2x3fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix2x4fv" => UniformMatrix2x4fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix3x2fv" => UniformMatrix3x2fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix3x4fv" => UniformMatrix3x4fv {
                    location,
                    transpose,
                    data,
                },
                "uniformMatrix4x2fv" => UniformMatrix4x2fv {
                    location,
                    transpose,
                    data,
                },
                _ => UniformMatrix4x3fv {
                    location,
                    transpose,
                    data,
                },
            }
        },
        "createTexture" | "bindTexture" | "activeTexture"
        | "createSampler" | "bindSampler" | "getSamplerParameter" | "setSamplerParameter"
        | "texImage2D" | "texSubImage2D" | "texStorage2D" | "copyTexImage2D"
        | "copyTexSubImage2D" | "getTexParameter" | "setTexParameter" | "texImage3D"
        | "texSubImage3D" | "texStorage3D" | "copyTexSubImage3D" => {
            return textures::decode::<E>(cx, &name);
        },
        "createRenderbuffer" | "bindRenderbuffer" | "renderbufferStorage" | "renderbufferStorageMultisample"
        | "getInternalformatParameter"
        | "getRenderbufferParameter" | "framebufferRenderbuffer" | "getFramebufferAttachmentParameter" => {
            return renderbuffers::decode::<E>(cx, &name);
        },
        _ => return stencil::decode::<E>(cx, &name),
    })
}
