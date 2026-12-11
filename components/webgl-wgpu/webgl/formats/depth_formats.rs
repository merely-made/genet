// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use wgpu::TextureFormat::*;

const DEPTH_COMPONENT: u32 = 0x1902;
const DEPTH_STENCIL: u32 = 0x84f9;

const fn depth_row(
    internal: u32,
    external: u32,
    ty: u32,
    bytes: u32,
    storage: wgpu::TextureFormat,
) -> FormatRow {
    let mut row = FormatRow::new(internal, external, ty, bytes, storage, Packing::Copy);
    row.webgl2_only = true;
    row
}

// Keep the original packed bytes through pixel-store unpacking. Depth
// texture uploads convert these words into native renderable aspects.
pub(super) const ROWS: &[FormatRow] = &[
    depth_row(0x81a5, DEPTH_COMPONENT, USHORT, 2, Depth16Unorm),
    depth_row(0x81a5, DEPTH_COMPONENT, UINT, 4, Depth16Unorm),
    depth_row(0x81a6, DEPTH_COMPONENT, UINT, 4, Depth24Plus),
    depth_row(0x8cac, DEPTH_COMPONENT, FLOAT, 4, Depth32Float),
    depth_row(0x88f0, DEPTH_STENCIL, UINT_24_8, 4, Depth24PlusStencil8),
    depth_row(0x8cad, DEPTH_STENCIL, 0x8dad, 8, Depth32FloatStencil8),
    depth_row(DEPTH_COMPONENT, DEPTH_COMPONENT, USHORT, 2, Depth16Unorm),
    depth_row(DEPTH_COMPONENT, DEPTH_COMPONENT, UINT, 4, Depth24Plus),
    depth_row(
        DEPTH_STENCIL,
        DEPTH_STENCIL,
        UINT_24_8,
        4,
        Depth24PlusStencil8,
    ),
];
