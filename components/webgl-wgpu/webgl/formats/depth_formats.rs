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
pub(super) const SIZED: &[FormatRow] = &[
    depth_row(0x81a5, DEPTH_COMPONENT, USHORT, 2, Depth16Unorm),
    depth_row(0x81a5, DEPTH_COMPONENT, UINT, 4, Depth16Unorm),
    depth_row(0x81a6, DEPTH_COMPONENT, UINT, 4, Depth24Plus),
    depth_row(0x8cac, DEPTH_COMPONENT, FLOAT, 4, Depth32Float),
    depth_row(0x88f0, DEPTH_STENCIL, UINT_24_8, 4, Depth24PlusStencil8),
    depth_row(0x8cad, DEPTH_STENCIL, 0x8dad, 8, Depth32FloatStencil8),
];

// These unsized WebGL 2 rows are also allowed by WEBGL_depth_texture.
pub(super) const LEGACY: &[FormatRow] = &[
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

pub(in crate::webgl) fn is_legacy_depth_format(format: u32) -> bool {
    matches!(format, DEPTH_COMPONENT | DEPTH_STENCIL)
}

pub(in crate::webgl) fn legacy_depth_format(
    [internal, external, ty]: [u32; 3],
) -> Result<Option<FormatRow>, WebGlError> {
    if !is_legacy_depth_format(internal)
        && !is_legacy_depth_format(external)
        && !matches!(ty, USHORT | UINT | UINT_24_8)
    {
        return Ok(None);
    }
    LEGACY
        .iter()
        .find(|row| row.internal == internal && row.external == external && row.ty == ty)
        .copied()
        .map(Some)
        .ok_or(WebGlError::InvalidOperation)
}

pub(in crate::webgl) fn legacy_depth_supported(device: &wgpu::Device) -> bool {
    use wgpu::TextureUsages as U;
    let features = device.features();
    R32Float.sample_type(None, Some(features))
        == Some(wgpu::TextureSampleType::Float { filterable: true })
        && R32Float
            .guaranteed_format_features(features)
            .allowed_usages
            .contains(U::TEXTURE_BINDING | U::RENDER_ATTACHMENT)
        && LEGACY.iter().all(|row| row.storage_usage(device).is_ok())
}
