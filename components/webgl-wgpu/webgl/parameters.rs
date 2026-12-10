// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::Reply;

impl WebGlContext {
    pub(super) fn parameter(&mut self, name: u32) -> Result<Reply, WebGlError> {
        let result = match name {
            0x1f00 => Reply::Text("Genet".into()),
            0x1f01 => Reply::Text("WebGL over wgpu".into()),
            0x1f02 => Reply::Text(
                match self.profile {
                    Profile::WebGl1 => "WebGL 1.0",
                    Profile::WebGl2 => "WebGL 2.0",
                }
                .into(),
            ),
            0x8b8c => Reply::Text(
                match self.profile {
                    Profile::WebGl1 => "WebGL GLSL ES 1.0",
                    Profile::WebGl2 => "WebGL GLSL ES 3.00",
                }
                .into(),
            ),
            0x0d05 => Reply::Int(i64::from(self.pack_alignment)),
            0x0cf5 => Reply::Int(i64::from(self.unpack_alignment)),
            0x9240 => Reply::Bool(self.unpack_flip_y),
            0x9241 => Reply::Bool(self.unpack_premultiply_alpha),
            0x9243 => Reply::Int(i64::from(self.unpack_color_conversion)),
            0x0d33 => Reply::Int(i64::from(
                self.canvas.device.limits().max_texture_dimension_2d,
            )),
            0x8869 => Reply::Int(MAX_VERTEX_ATTRIBS as i64),
            0x8872 | 0x8b4d => Reply::Int(MAX_TEXTURE_IMAGE_UNITS as i64),
            0x8b9a => Reply::Int(0x1401),
            0x8b9b => Reply::Int(0x1908),
            0x0b44 | 0x0b71 | 0x0bd0 | 0x0be2 | 0x0c11 => Reply::Bool(*self.capability(name)?),
            _ => return Err(WebGlError::InvalidEnum),
        };
        Ok(result)
    }
}
