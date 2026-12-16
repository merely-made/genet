// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{ContextAttributes, ObjectId};

#[derive(Debug, PartialEq)]
pub enum Reply {
    None,
    Null,
    Bool(bool),
    Int(i64),
    Float(f32),
    Float2([f32; 2]),
    Float4([f32; 4]),
    Text(String),
    Extensions(Vec<String>),
    Extension {
        name: String,
        constants: Vec<(String, u32)>,
    },
    UIntList(Vec<u32>),
    Bytes(Vec<u8>),
    Object(ObjectId),
    ObjectList(Vec<ObjectId>),
    Uniform(UniformValue),
    Attributes(ContextAttributes),
    ActiveInfo {
        name: String,
        size: u32,
        ty: u32,
    },
    ShaderPrecisionFormat {
        range_min: i32,
        range_max: i32,
        precision: i32,
    },
    DrawingBuffer {
        width: u32,
        height: u32,
        external_texture_key: Option<u64>,
    },
    PixelRows {
        /// Offset of the first pixel written, relative to the requested rectangle.
        x: u32,
        y: u32,
        row_bytes: u32,
        destination_stride: u64,
        bytes: Vec<u8>,
    },
}

#[derive(Debug, PartialEq)]
pub enum UniformValue {
    Float(Vec<f32>),
    Int(Vec<i32>),
    UInt(Vec<u32>),
    Bool(Vec<bool>),
}
