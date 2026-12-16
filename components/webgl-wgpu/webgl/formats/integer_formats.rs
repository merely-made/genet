// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use wgpu::TextureFormat::*;

const RED_INTEGER: u32 = 0x8d94;
const RG_INTEGER: u32 = 0x8228;
const RGB_INTEGER: u32 = 0x8d98;
const RGBA_INTEGER: u32 = 0x8d99;

pub(super) const ROWS: &[FormatRow] = &[
    FormatRow::new(0x8231, RED_INTEGER, BYTE, 1, R8Sint, Copy),
    FormatRow::new(0x8232, RED_INTEGER, UBYTE, 1, R8Uint, Copy),
    FormatRow::new(0x8233, RED_INTEGER, SHORT, 2, R16Sint, Copy),
    FormatRow::new(0x8234, RED_INTEGER, USHORT, 2, R16Uint, Copy),
    FormatRow::new(0x8235, RED_INTEGER, INT, 4, R32Sint, Copy),
    FormatRow::new(0x8236, RED_INTEGER, UINT, 4, R32Uint, Copy),
    FormatRow::new(0x8237, RG_INTEGER, BYTE, 2, Rg8Sint, Copy),
    FormatRow::new(0x8238, RG_INTEGER, UBYTE, 2, Rg8Uint, Copy),
    FormatRow::new(0x8239, RG_INTEGER, SHORT, 4, Rg16Sint, Copy),
    FormatRow::new(0x823a, RG_INTEGER, USHORT, 4, Rg16Uint, Copy),
    FormatRow::new(0x823b, RG_INTEGER, INT, 8, Rg32Sint, Copy),
    FormatRow::new(0x823c, RG_INTEGER, UINT, 8, Rg32Uint, Copy),
    rgb_integer(0x8d8f, BYTE, 1, Rgba8Sint),
    rgb_integer(0x8d7d, UBYTE, 1, Rgba8Uint),
    rgb_integer(0x8d89, SHORT, 2, Rgba16Sint),
    rgb_integer(0x8d77, USHORT, 2, Rgba16Uint),
    rgb_integer(0x8d83, INT, 4, Rgba32Sint),
    rgb_integer(0x8d71, UINT, 4, Rgba32Uint),
    FormatRow::new(0x8d8e, RGBA_INTEGER, BYTE, 4, Rgba8Sint, Copy),
    FormatRow::new(0x8d7c, RGBA_INTEGER, UBYTE, 4, Rgba8Uint, Copy),
    FormatRow::new(0x8d88, RGBA_INTEGER, SHORT, 8, Rgba16Sint, Copy),
    FormatRow::new(0x8d76, RGBA_INTEGER, USHORT, 8, Rgba16Uint, Copy),
    FormatRow::new(0x8d82, RGBA_INTEGER, INT, 16, Rgba32Sint, Copy),
    FormatRow::new(0x8d70, RGBA_INTEGER, UINT, 16, Rgba32Uint, Copy),
    FormatRow::new(0x906f, RGBA_INTEGER, UINT_2_10_10_10, 4, Rgb10a2Uint, Copy),
];

const fn rgb_integer(
    id: u32,
    ty: u32,
    component_bytes: u8,
    storage: wgpu::TextureFormat,
) -> FormatRow {
    FormatRow::new(
        id,
        RGB_INTEGER,
        ty,
        component_bytes as u32 * 3,
        storage,
        ExpandRgb {
            component_bytes,
            one: 1,
        },
    )
    .sampled_only()
}
