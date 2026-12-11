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
    Null,
}
