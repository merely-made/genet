// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use script_runtime_api::WebGlHandler;
use webgl_api::{Command, Reply};

use super::{Context, Registry};

pub(super) struct NativeWebGl {
    pub(super) context: Context,
    pub(super) external_key: u64,
    pub(super) registry: Registry,
}

impl Drop for NativeWebGl {
    fn drop(&mut self) {
        self.registry
            .lock()
            .expect("WebGL registry lock")
            .remove(&self.external_key);
    }
}

impl WebGlHandler for NativeWebGl {
    fn dispatch(&mut self, command: Command) -> Reply {
        let mut context = self.context.lock().expect("WebGL context lock");
        let mut reply = context.dispatch(command);
        if let Reply::DrawingBuffer {
            width,
            external_texture_key,
            ..
        } = &mut reply
        {
            if *width != 0 {
                *external_texture_key = Some(self.external_key);
            }
        }
        reply
    }
}
