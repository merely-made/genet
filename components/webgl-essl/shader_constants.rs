/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::validate::{StageLocationLimits, UniformVectorLimits};

const DRAW_BUFFERS: &str = "gl_MaxDrawBuffers";
const VERTEX_UNIFORMS: &str = "gl_MaxVertexUniformVectors";
const FRAGMENT_UNIFORMS: &str = "gl_MaxFragmentUniformVectors";
pub(crate) const NAMES: [&str; 3] = [DRAW_BUFFERS, VERTEX_UNIFORMS, FRAGMENT_UNIFORMS];

#[derive(Clone, Copy)]
pub(crate) struct ShaderConstants {
    max_draw_buffers: i32,
    uniforms: UniformVectorLimits,
}

impl ShaderConstants {
    pub(crate) fn new(
        version: u32,
        locations: StageLocationLimits,
        uniforms: UniformVectorLimits,
    ) -> Self {
        Self {
            max_draw_buffers: locations.max_draw_buffers(version),
            uniforms,
        }
    }

    pub(crate) fn get(self, name: &str) -> Option<i32> {
        match name {
            DRAW_BUFFERS => Some(self.max_draw_buffers),
            VERTEX_UNIFORMS => Some(i32::try_from(self.uniforms.vertex).unwrap_or(i32::MAX)),
            FRAGMENT_UNIFORMS => Some(i32::try_from(self.uniforms.fragment).unwrap_or(i32::MAX)),
            _ => None,
        }
    }
}
