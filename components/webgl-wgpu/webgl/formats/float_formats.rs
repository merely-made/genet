// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use wgpu::TextureFormat::*;

#[derive(Clone, Copy)]
pub(in crate::webgl) enum FloatPrecision {
    Full,
    Half,
}

impl FloatPrecision {
    pub(in crate::webgl) fn for_storage(format: wgpu::TextureFormat) -> Option<Self> {
        Some(match format {
            R32Float | Rg32Float | Rgba32Float => Self::Full,
            R16Float | Rg16Float | Rgba16Float => Self::Half,
            _ => return None,
        })
    }

    pub(in crate::webgl) fn supported(
        self,
        profile: Profile,
        device: &wgpu::Device,
        linear: bool,
    ) -> bool {
        use wgpu::TextureUsages as U;
        let formats: &[wgpu::TextureFormat] = match (profile, self) {
            (Profile::WebGl1, Self::Full) => &[Rgba32Float],
            (Profile::WebGl1, Self::Half) => &[Rgba16Float],
            (Profile::WebGl2, Self::Full) => &[R32Float, Rg32Float, Rgba32Float],
            (Profile::WebGl2, Self::Half) => &[R16Float, Rg16Float, Rgba16Float],
        };
        let features = device.features();
        formats.iter().all(|format| {
            format
                .guaranteed_format_features(features)
                .allowed_usages
                .contains(U::TEXTURE_BINDING | U::COPY_SRC | U::COPY_DST)
                && (!linear
                    || format.sample_type(None, Some(features))
                        == Some(wgpu::TextureSampleType::Float { filterable: true }))
        })
    }
}

const fn legacy_row(format: u32, precision: FloatPrecision) -> FormatRow {
    let (ty, component_bytes, one, native) = match precision {
        FloatPrecision::Full => (FLOAT, 4, 0x3f800000, Rgba32Float),
        FloatPrecision::Half => (HALF_FLOAT_OES, 2, 0x3c00, Rgba16Float),
    };
    let (channels, packing) = match format {
        RGBA => (4, Copy),
        RGB => (3, ExpandRgb { component_bytes, one }),
        LUMINANCE_ALPHA => (2, LegacyFloat),
        _ => (1, LegacyFloat),
    };
    FormatRow::new(format, format, ty, channels * component_bytes as u32, native, packing)
        .sampled_only()
}

const LEGACY: &[FormatRow] = &[
    legacy_row(RGBA, FloatPrecision::Full),
    legacy_row(RGB, FloatPrecision::Full),
    legacy_row(ALPHA, FloatPrecision::Full),
    legacy_row(LUMINANCE, FloatPrecision::Full),
    legacy_row(LUMINANCE_ALPHA, FloatPrecision::Full),
    legacy_row(RGBA, FloatPrecision::Half),
    legacy_row(RGB, FloatPrecision::Half),
    legacy_row(ALPHA, FloatPrecision::Half),
    legacy_row(LUMINANCE, FloatPrecision::Half),
    legacy_row(LUMINANCE_ALPHA, FloatPrecision::Half),
];

impl FormatRow {
    pub(in crate::webgl) fn is_legacy_float(self) -> bool {
        self.internal == self.external && matches!(self.ty, FLOAT | HALF_FLOAT_OES)
    }
}

impl WebGlContext {
    pub(in crate::webgl) fn image_upload_format(
        &self,
        internal: u32,
        external: u32,
        ty: u32,
    ) -> Result<FormatRow, WebGlError> {
        use crate::webgl::extensions::{FLOAT_TEXTURE, HALF_FLOAT_TEXTURE};
        let extension = match ty {
            FLOAT => Some(FLOAT_TEXTURE),
            HALF_FLOAT_OES => Some(HALF_FLOAT_TEXTURE),
            _ => None,
        };
        if self.profile == Profile::WebGl1
            && extension.is_some_and(|extension| self.extensions.has(extension))
        {
            let valid = |format| matches!(format, RGB | RGBA | ALPHA | LUMINANCE | LUMINANCE_ALPHA);
            if !valid(internal) || !valid(external) {
                return Err(WebGlError::InvalidEnum);
            }
            return LEGACY
                .iter()
                .find(|row| row.internal == internal && row.external == external && row.ty == ty)
                .copied()
                .ok_or(WebGlError::InvalidOperation);
        }
        upload_format(self.profile, internal, external, ty)
            .ok_or_else(|| upload_format_error(self.profile, internal, external, ty))
    }
}

// Floating-point color rendering is admitted by color-buffer extensions, not core.
pub(super) const ROWS: &[FormatRow] = &[
    FormatRow::new(0x822d, RED, HALF_FLOAT, 2, R16Float, Copy).sampled_only(),
    FormatRow::new(0x822d, RED, FLOAT, 4, R16Float, FloatToHalf { channels: 1 }).sampled_only(),
    FormatRow::new(0x822e, RED, FLOAT, 4, R32Float, Copy).sampled_only(),
    FormatRow::new(0x822f, RG, HALF_FLOAT, 4, Rg16Float, Copy).sampled_only(),
    FormatRow::new(0x822f, RG, FLOAT, 8, Rg16Float, FloatToHalf { channels: 2 }).sampled_only(),
    FormatRow::new(0x8230, RG, FLOAT, 8, Rg32Float, Copy).sampled_only(),
    FormatRow::new(
        0x881b,
        RGB,
        HALF_FLOAT,
        6,
        Rgba16Float,
        ExpandRgb {
            component_bytes: 2,
            one: 0x3c00,
        },
    )
    .sampled_only(),
    FormatRow::new(
        0x881b,
        RGB,
        FLOAT,
        12,
        Rgba16Float,
        FloatToHalf { channels: 3 },
    )
    .sampled_only(),
    FormatRow::new(
        0x8815,
        RGB,
        FLOAT,
        12,
        Rgba32Float,
        ExpandRgb {
            component_bytes: 4,
            one: 0x3f800000,
        },
    )
    .sampled_only(),
    FormatRow::new(0x881a, RGBA, HALF_FLOAT, 8, Rgba16Float, Copy).sampled_only(),
    FormatRow::new(
        0x881a,
        RGBA,
        FLOAT,
        16,
        Rgba16Float,
        FloatToHalf { channels: 4 },
    )
    .sampled_only(),
    FormatRow::new(0x8814, RGBA, FLOAT, 16, Rgba32Float, Copy).sampled_only(),
    FormatRow::new(0x8c3a, RGB, UINT_10F_11F_11F, 4, Rg11b10Ufloat, Copy).sampled_only(),
    FormatRow::new(
        0x8c3a,
        RGB,
        HALF_FLOAT,
        6,
        Rg11b10Ufloat,
        PackedFloat {
            shared_exponent: false,
        },
    )
    .sampled_only(),
    FormatRow::new(
        0x8c3a,
        RGB,
        FLOAT,
        12,
        Rg11b10Ufloat,
        PackedFloat {
            shared_exponent: false,
        },
    )
    .sampled_only(),
    FormatRow::new(0x8c3d, RGB, UINT_5_9_9_9, 4, Rgb9e5Ufloat, Copy).sampled_only(),
    FormatRow::new(
        0x8c3d,
        RGB,
        HALF_FLOAT,
        6,
        Rgb9e5Ufloat,
        PackedFloat {
            shared_exponent: true,
        },
    )
    .sampled_only(),
    FormatRow::new(
        0x8c3d,
        RGB,
        FLOAT,
        12,
        Rgb9e5Ufloat,
        PackedFloat {
            shared_exponent: true,
        },
    )
    .sampled_only(),
];
