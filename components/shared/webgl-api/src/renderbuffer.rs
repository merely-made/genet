// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::ObjectId;

#[derive(Debug, PartialEq)]
pub enum RenderbufferCommand {
    Create,
    Bind {
        target: u32,
        renderbuffer: ObjectId,
    },
    Storage {
        target: u32,
        internal_format: u32,
        width: i32,
        height: i32,
    },
    StorageMultisample {
        target: u32,
        samples: i32,
        internal_format: u32,
        width: i32,
        height: i32,
    },
    InternalformatParameter {
        target: u32,
        internal_format: u32,
        pname: u32,
    },
    Parameter {
        target: u32,
        pname: u32,
    },
    Attach {
        target: u32,
        attachment: u32,
        renderbuffer_target: u32,
        renderbuffer: ObjectId,
    },
    AttachmentParameter {
        target: u32,
        attachment: u32,
        pname: u32,
    },
}
