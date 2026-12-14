// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

/// A handle issued by one context. Zero is the WebIDL null object.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct ObjectId(pub u64);

impl ObjectId {
    pub const NULL: Self = Self(0);
    pub const FOREIGN: Self = Self(u64::MAX);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectKind {
    Buffer,
    Shader,
    Program,
    Texture,
    Framebuffer,
    Renderbuffer,
    UniformLocation,
    VertexArray,
    Sampler,
    Query,
    Sync,
    TransformFeedback,
}

#[derive(Debug, PartialEq)]
pub enum BufferData {
    Size(i64),
    Bytes(Vec<u8>),
    /// Source window outside the client view. Do not copy the backing store.
    InvalidRange,
    Null,
}

#[derive(Debug, PartialEq)]
pub enum VertexAttribIntegerCommand {
    Pointer {
        index: u32,
        size: i32,
        ty: u32,
        stride: i32,
        offset: i64,
    },
    Value {
        index: u32,
        signed: bool,
        words: Vec<u32>,
    },
}

#[derive(Debug, PartialEq)]
pub enum SamplerCommand {
    Create,
    Bind {
        unit: u32,
        sampler: ObjectId,
    },
    Parameter {
        sampler: ObjectId,
        pname: u32,
    },
    SetParameter {
        sampler: ObjectId,
        pname: u32,
        value: f64,
    },
}

#[derive(Debug, PartialEq)]
pub struct UniformList<T> {
    pub values: Vec<T>,
    pub src_offset: u64,
    pub src_length: u32,
}
