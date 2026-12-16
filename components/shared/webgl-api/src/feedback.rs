// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::ObjectId;

#[derive(Clone, Debug, PartialEq)]
pub enum TransformFeedbackCommand {
    Create,
    Bind {
        target: u32,
        object: ObjectId,
    },
    Varyings {
        program: ObjectId,
        names: Vec<String>,
        mode: u32,
    },
    Varying {
        program: ObjectId,
        index: u32,
    },
    BindBuffer {
        target: u32,
        index: u32,
        buffer: ObjectId,
        range: Option<(i64, i64)>,
    },
    IndexedParameter {
        name: u32,
        index: u32,
    },
    Begin(u32),
    End,
    Pause,
    Resume,
}
