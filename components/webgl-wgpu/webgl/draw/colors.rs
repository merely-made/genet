// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::framebuffers::ColorTarget;
use webgl_essl::ast::TypeKind;
use wgpu::{TextureFormat, TextureSampleType};

pub(super) struct DrawColors {
    targets: Vec<Option<ColorTarget>>,
    pub(super) scratch: Option<allocation::Texture>,
    pub(super) states: Vec<Option<wgpu::ColorTargetState>>,
    pub(super) blend_constant: Option<wgpu::Color>,
    pub(super) extent: (u32, u32),
    pub(super) multisample: wgpu::MultisampleState,
}

impl DrawColors {
    pub(super) fn attachments(&self) -> Vec<Option<wgpu::RenderPassColorAttachment<'_>>> {
        self.targets
            .iter()
            .map(|target| target.as_ref().map(ColorTarget::load))
            .collect()
    }
}

impl WebGlContext {
    pub(super) fn prepare_draw_colors(
        &self,
        reflection: &ProgramReflection,
        has_depth_stencil: bool,
    ) -> Result<DrawColors, WebGlError> {
        let extent = self
            .framebuffer_extent()
            .ok_or(WebGlError::InvalidFramebufferOperation)?;
        let mut result = DrawColors {
            targets: Vec::new(),
            scratch: None,
            states: Vec::new(),
            blend_constant: None,
            extent,
            multisample: wgpu::MultisampleState::default(),
        };
        if self.feedback.discard {
            return Ok(result);
        }
        let sample_count = self.framebuffer_sample_count(self.bound_framebuffer);
        if self.color_mask != [false; 4] {
            for (index, target) in self.draw_color_targets().into_iter().enumerate() {
                let output = output_type(reflection, index);
                let state = match (&target, output) {
                    (None, _) => None,
                    (Some(_), None) if self.profile == Profile::WebGl1 => None,
                    (Some(_), None) => return Err(WebGlError::InvalidOperation),
                    (Some(target), Some(output)) => Some(self.target_pipeline_state(
                        target,
                        output,
                        &mut result.blend_constant,
                    )?),
                };
                result
                    .targets
                    .push(if state.is_some() { target } else { None });
                result.states.push(state);
            }
        }
        if !has_depth_stencil && result.states.iter().all(Option::is_none) {
            // WebGPU needs a raster attachment, even when GL has no enabled
            // color output. A write-disabled private target retains raster and
            // occlusion behavior without modifying a disabled GL image.
            let format = match output_type(reflection, 0) {
                Some(TextureSampleType::Sint) => TextureFormat::Rgba8Sint,
                Some(TextureSampleType::Uint) => TextureFormat::Rgba8Uint,
                _ => TextureFormat::Rgba8Unorm,
            };
            let texture = allocation::texture(
                &self.canvas.device,
                &wgpu::TextureDescriptor {
                    label: Some("WebGL raster without a color target"),
                    size: wgpu::Extent3d {
                        width: extent.0,
                        height: extent.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                },
            )?;
            result.targets = vec![Some(ColorTarget {
                view: texture.create_view(&Default::default()),
                format,
                size: extent,
                depth_slice: None,
                implicit_alpha: false,
                sample_count,
            })];
            result.scratch = Some(texture);
            result.states = vec![Some(wgpu::ColorTargetState {
                format,
                write_mask: wgpu::ColorWrites::empty(),
                blend: None,
            })];
        }
        // Native alpha-to-coverage needs a blendable attachment with alpha at
        // location 0, as well as the shader's corresponding floating output.
        let alpha_target = result.states.first().and_then(Option::as_ref).is_some_and(|state| {
            framebuffers::color_bits(state.format)[3] != 0
                && state.format.guaranteed_format_features(self.canvas.device.features())
                    .flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
        });
        let alpha_output = alpha_target
            && (reflection.legacy_color_output
                || reflection.fragment_outputs.iter().any(|output| {
                    output.location == 0 && output.kind == TypeKind::Vec4
                }));
        result.multisample = self.sample_coverage.pipeline(sample_count, alpha_output);
        Ok(result)
    }

    fn target_pipeline_state(
        &self,
        target: &ColorTarget,
        output: TextureSampleType,
        constant: &mut Option<wgpu::Color>,
    ) -> Result<wgpu::ColorTargetState, WebGlError> {
        use TextureSampleType as S;
        let integer = match (target.format.sample_type(None, None), output) {
            (Some(S::Float { .. }), S::Float { .. }) => false,
            (Some(S::Sint), S::Sint) | (Some(S::Uint), S::Uint) => true,
            _ => return Err(WebGlError::InvalidOperation),
        };
        let mut write_mask = self.color_mask;
        if target.implicit_alpha {
            write_mask[3] = false;
        }
        let blend = self.draw_blend(Some(target.format), integer)?;
        if let Some(value) = blend.and_then(|blend| blend.constant) {
            if constant.is_some_and(|existing| existing != value) {
                return Err(WebGlError::InvalidOperation);
            }
            *constant = Some(value);
        }
        Ok(wgpu::ColorTargetState {
            format: target.format,
            write_mask: color_writes_from_mask(write_mask),
            blend: blend.map(|blend| blend.state),
        })
    }
}

fn output_type(reflection: &ProgramReflection, index: usize) -> Option<TextureSampleType> {
    use TypeKind as T;
    if index == 0 && reflection.legacy_color_output {
        return Some(TextureSampleType::Float { filterable: false });
    }
    let kind = reflection
        .fragment_outputs
        .iter()
        .find(|output| {
            (index as u32)
                .checked_sub(output.location)
                .is_some_and(|element| element < output.array_length.unwrap_or(1))
        })?
        .kind;
    Some(match kind {
        T::Int | T::Ivec2 | T::Ivec3 | T::Ivec4 => TextureSampleType::Sint,
        T::Uint | T::Uvec2 | T::Uvec3 | T::Uvec4 => TextureSampleType::Uint,
        _ => TextureSampleType::Float { filterable: false },
    })
}
