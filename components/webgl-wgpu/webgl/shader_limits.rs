// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_essl::validate::StageLocationLimits;
use webgl_essl::{ContextShaderLimits, TextureUnitLimits};

// The translator currently reserves eight interstage locations.
const VARYING_VECTORS: u32 = 8;

impl WebGlContext {
    // The WebGL context selects both limits even for ESSL 1.00 in WebGL 2.
    pub(super) fn shader_name_limit(&self) -> usize {
        match self.profile {
            Profile::WebGl1 => 256,
            Profile::WebGl2 => 1024,
        }
    }

    pub(super) fn shader_limits(&self) -> ContextShaderLimits {
        let device = self.canvas.device.limits();
        let attributes = self.max_vertex_attribs();
        let units = self.texture_image_units();
        ContextShaderLimits {
            locations: StageLocationLimits {
                vertex_attributes: attributes,
                fragment_outputs: self.color_slot_limit() as u32,
            },
            uniforms: uniform_buffers::default_uniform_limits(&device),
            varying_vectors: device.max_inter_stage_shader_variables.min(VARYING_VECTORS),
            textures: TextureUnitLimits {
                vertex: units,
                fragment: units,
                combined: units,
            },
            max_token_bytes: self.shader_name_limit(),
        }
    }

    pub(super) fn max_vertex_attribs(&self) -> u32 {
        self.canvas
            .device
            .limits()
            .max_vertex_attributes
            .min(MAX_VERTEX_ATTRIBS as u32)
    }

    pub(super) fn texture_image_units(&self) -> u32 {
        let limits = self.canvas.device.limits();
        let units = (MAX_TEXTURE_IMAGE_UNITS as u32)
            .min(limits.max_sampled_textures_per_shader_stage)
            .min(limits.max_samplers_per_shader_stage)
            .min(limits.max_bindings_per_bind_group.saturating_sub(1) / 2);
        if self.profile == Profile::WebGl2 {
            // Every integer texture needs its own uniform companion, with
            // room for the normal linked default-uniform block as well.
            units.min(
                limits
                    .max_uniform_buffers_per_shader_stage
                    .saturating_sub(1),
            )
        } else {
            units
        }
    }

    pub(super) fn vertex_attrib_index(&self, index: u32) -> Result<usize, WebGlError> {
        if index >= self.max_vertex_attribs() {
            return Err(WebGlError::InvalidValue);
        }
        Ok(index as usize)
    }
}

pub(super) fn validate_sample_bindings(
    device: &wgpu::Device,
    reflection: &ProgramReflection,
) -> Result<(), &'static str> {
    let limits = device.limits();
    let integer = reflection
        .samplers
        .iter()
        .filter(|sampler| samplers::integer_class(sampler.kind.class))
        .count();
    let sampled = reflection.samplers.len();
    if sampled > limits.max_sampled_textures_per_shader_stage as usize
        || sampled - integer > limits.max_samplers_per_shader_stage as usize
        || integer + usize::from(reflection.uniform_block_size != 0)
            + usize::from(reflection.mip_sizes.is_some())
            > limits.max_uniform_buffers_per_shader_stage as usize
        || reflection.mip_sizes.as_ref().is_some_and(|table| {
            use webgl_essl::reflect::MipSizeTable;
            table.binding >= limits.max_bindings_per_bind_group
                || table.samplers.len() as u64 * u64::from(MipSizeTable::LEVELS) * 16
                    > limits.max_uniform_buffer_binding_size
        })
        || reflection
            .samplers
            .iter()
            .any(|sampler| sampler.sampler_binding >= limits.max_bindings_per_bind_group)
    {
        return Err("program link failed: linked sampler bindings exceed device limits");
    }
    Ok(())
}
