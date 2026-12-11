// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::reflect::MipSizeTable;

use super::*;

pub(in crate::webgl) struct SamplerMipSizes {
    pub binding: u32,
    pub extents: Vec<[u32; 4]>,
}

impl WebGlContext {
    pub(super) fn sampler_mip_sizes(
        &self,
        id: Option<WebGlTextureId>,
        kind: TextureKind,
        sampling: TextureSampling,
        binding: u32,
    ) -> SamplerMipSizes {
        let mut result = SamplerMipSizes {
            binding,
            extents: vec![[0; 4]; MipSizeTable::LEVELS as usize],
        };
        let Some(id) = id else { return result };
        let texture = self.textures.get(&id);
        if let Some(texture) = texture.filter(|texture| texture.immutable_levels > 0) {
            let Some(gpu) = &texture.gpu else {
                return result;
            };
            let texture = &gpu.texture;
            let last = texture.mip_level_count() - 1;
            let base = sampling.base_level.min(last);
            let max = sampling.max_level.clamp(base, last);
            for (index, level) in (base..=max).enumerate() {
                let size = texture.size().mip_level_size(level, texture.dimension());
                result.extents[index] = [size.width, size.height, size.depth_or_array_layers, 0];
            }
            return result;
        }

        let base = sampling.base_level;
        let Some(base_images) = self.mutable_level_images(id, kind, base) else {
            return result;
        };
        let image = base_images[0];
        let largest = match kind {
            TextureKind::Texture3D => image.size.0.max(image.size.1).max(image.depth_or_layers),
            _ => image.size.0.max(image.size.1),
        };
        if largest == 0 {
            return result;
        }
        // A mutable level is independently defined; its dimensions need not
        // match a canonical mip chain when the minification filter uses only base.
        let max = sampling.max_level.min(base + largest.ilog2());
        for (index, level) in (base..=max).enumerate() {
            let Some(images) = self.mutable_level_images(id, kind, level) else {
                continue;
            };
            let image = images[0];
            if image.gpu.is_some() {
                result.extents[index] = [image.size.0, image.size.1, image.depth_or_layers, 0];
            }
        }
        result
    }
}
