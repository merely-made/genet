// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::ObjectId;

#[derive(Debug, PartialEq)]
pub enum UniformBlockCommand {
    Indices {
        program: ObjectId,
        names: Vec<String>,
    },
    Uniforms {
        program: ObjectId,
        indices: Vec<u32>,
        pname: u32,
    },
    Index {
        program: ObjectId,
        name: String,
    },
    Parameter {
        program: ObjectId,
        index: u32,
        pname: u32,
    },
    Name {
        program: ObjectId,
        index: u32,
    },
    Binding {
        program: ObjectId,
        index: u32,
        binding: u32,
    },
}
