// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use wgpu::TextureFormat::*;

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
