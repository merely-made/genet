// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! A context with resource identity for DOM and lifetime tests that need no GPU.

use script_runtime_api::{WebGlFactory, WebGlHandler};
use webgl_api::{Command, ContextRequest, ObjectId, Reply};

pub fn factory() -> WebGlFactory {
    Box::new(|request| {
        Some(Box::new(InertWebGl {
            request,
            next: 1,
            error: 0,
        }))
    })
}

struct InertWebGl {
    request: ContextRequest,
    next: u64,
    error: i64,
}

impl WebGlHandler for InertWebGl {
    fn dispatch(&mut self, command: Command) -> Reply {
        match command {
            Command::Resize { width, height } => {
                self.request.width = width;
                self.request.height = height;
                self.buffer_info()
            },
            Command::DrawingBufferInfo => self.buffer_info(),
            Command::GetContextAttributes => Reply::Attributes(self.request.attributes),
            Command::CreateBuffer
            | Command::CreateShader(_)
            | Command::CreateProgram
            | Command::CreateTexture => {
                let object = ObjectId(self.next);
                self.next += 1;
                Reply::Object(object)
            },
            Command::IsObject { object, .. } => Reply::Bool(object.0 != 0 && object.0 < self.next),
            Command::GetError => Reply::Int(std::mem::take(&mut self.error)),
            Command::BindBuffer {
                buffer: ObjectId::FOREIGN,
                ..
            } => {
                self.error = 0x0502;
                Reply::None
            },
            _ => Reply::None,
        }
    }
}

impl InertWebGl {
    fn buffer_info(&self) -> Reply {
        Reply::DrawingBuffer {
            width: self.request.width,
            height: self.request.height,
            external_texture_key: None,
        }
    }
}
