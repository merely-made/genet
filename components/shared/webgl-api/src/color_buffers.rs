// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use crate::UniformList;

#[derive(Debug, PartialEq)]
pub enum ColorBufferCommand {
    DrawBuffers(Vec<u32>),
    ReadBuffer(u32),
    ClearBuffer {
        buffer: u32,
        draw_buffer: i32,
        value: ClearBufferValue,
    },
}

#[derive(Debug, PartialEq)]
pub enum ClearBufferValue {
    Float(UniformList<f32>),
    Signed(UniformList<i32>),
    Unsigned(UniformList<u32>),
    DepthStencil { depth: f32, stencil: i32 },
}
