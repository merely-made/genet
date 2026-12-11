// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

pub(super) const SAMPLE_ALPHA_TO_COVERAGE: u32 = 0x809e;
pub(super) const SAMPLE_COVERAGE: u32 = 0x80a0;
pub(super) const SAMPLES: u32 = 0x80a9;

pub(super) struct SampleCoverage {
    pub enabled: bool,
    pub alpha_to_coverage: bool,
    pub value: f32,
    pub invert: bool,
}

impl Default for SampleCoverage {
    fn default() -> Self {
        Self {
            enabled: false,
            alpha_to_coverage: false,
            value: 1.0,
            invert: false,
        }
    }
}

impl SampleCoverage {
    pub fn set(&mut self, value: f32, invert: bool) {
        self.value = super::depth::clamp_depth(value);
        self.invert = invert;
    }

    pub fn pipeline(&self, count: u32, float_alpha_output: bool) -> wgpu::MultisampleState {
        let mask = if count > 1 && self.enabled {
            let covered = (self.value * count as f32).round() as u32;
            let first_samples = (1_u64 << covered) - 1;
            if self.invert {
                !first_samples
            } else {
                first_samples
            }
        } else {
            !0
        };
        wgpu::MultisampleState {
            count,
            mask,
            alpha_to_coverage_enabled: count > 1 && float_alpha_output && self.alpha_to_coverage,
        }
    }
}

pub(super) fn supported_samples(format: wgpu::TextureFormat, features: wgpu::Features) -> Vec<u32> {
    use wgpu::{TextureSampleType as Sample, TextureUsages};
    let format_features = format.guaranteed_format_features(features);
    if matches!(
        format.sample_type(None, None),
        Some(Sample::Sint | Sample::Uint)
    ) && !format.has_stencil_aspect()
        || !format_features
            .allowed_usages
            .contains(TextureUsages::RENDER_ATTACHMENT)
    {
        return Vec::new();
    }
    // Expose counts the enabled device profile guarantees, rather than
    // advertising adapter-specific extras that may not be enabled.
    format_features
        .flags
        .supported_sample_counts()
        .into_iter()
        .rev()
        .filter(|&count| count > 1)
        .collect()
}
