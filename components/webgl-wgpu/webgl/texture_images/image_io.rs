// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(in crate::webgl) fn image_target(target: u32) -> Result<(TextureKind, u32), WebGlError> {
    match target {
        TEXTURE_2D => Ok((TextureKind::Texture2D, 0)),
        0x8515..=0x851a => Ok((TextureKind::TextureCube, target - FIRST_CUBE_FACE)),
        _ => Err(WebGlError::InvalidEnum),
    }
}

pub(super) fn write_region(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    level: u32,
    layer: u32,
    region: Region,
    bytes: &[u8],
) {
    let [width, height] = region.size;
    let [x, y] = region.offset;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d { x, y, z: layer },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(
                width
                    * texture
                        .format()
                        .block_copy_size(None)
                        .expect("uncompressed color image"),
            ),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
