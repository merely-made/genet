// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl WebGlContext {
    pub(in crate::webgl::texture_images) fn refresh_compressed_chain(
        &mut self,
        id: WebGlTextureId,
        kind: TextureKind,
        changed: ImageAddress,
    ) -> Result<(), WebGlError> {
        let cube = kind == TextureKind::TextureCube;
        let face_count = if cube { 6 } else { 1 };
        let Some(base) = self.stored_block_image(id, kind, 0, 0) else {
            if cube {
                self.textures.remove(&id);
            }
            return Ok(());
        };
        let Some(format) = self.extensions.block_format(base.row.internal_format()) else {
            if cube {
                self.textures.remove(&id);
                return self.refresh_mutable_cube_base(id, changed.level, changed.face);
            }
            return Ok(());
        };
        let (width, height) = base.size;
        let layers = if cube { 1 } else { base.depth_or_layers };
        if base.gpu.is_none() {
            if cube {
                self.textures.remove(&id);
            }
            return Ok(());
        }
        let mip_count = (0..=width.max(height).ilog2())
            .take_while(|&level| {
                let size = ((width >> level).max(1), (height >> level).max(1));
                (0..face_count).all(|face| {
                    self.stored_block_image(id, kind, level, face)
                        .is_some_and(|image| {
                            image.size == size
                                && image.depth_or_layers == layers
                                && image.row.internal_format() == format.gl
                                && image.gpu.is_some()
                        })
                })
            })
            .count() as u32;
        if mip_count == 0 {
            self.textures.remove(&id);
            return Ok(());
        }
        let previous = self
            .textures
            .get(&id)
            .filter(|texture| {
                texture.size == (width, height) && texture.row.internal_format() == format.gl
            })
            .and_then(|texture| texture.gpu.as_ref())
            .filter(|gpu| gpu.texture.mip_level_count() == mip_count);
        if let Some(previous) = previous {
            // Level zero of a 2D or array image is already addressed in the
            // sampled texture, so that write does not need a second copy.
            if changed.level < mip_count && (cube || changed.level != 0) {
                let mut encoder = compressed_encoder(&self.canvas.device);
                let face = changed.face.unwrap_or(0);
                let source = self
                    .stored_block_image(id, kind, changed.level, face)
                    .expect("complete mip image");
                copy_blocks(&mut encoder, source, &previous.texture, changed.level, face);
                self.canvas.queue.submit([encoder.finish()]);
            }
            return Ok(());
        }
        let assembled =
            self.allocate_compressed(format, kind, [width, height, layers], mip_count, false)?;
        let target = &assembled.gpu.as_ref().expect("complete mip chain").texture;
        let mut encoder = compressed_encoder(&self.canvas.device);
        for level in 0..mip_count {
            for face in 0..face_count {
                let source = self
                    .stored_block_image(id, kind, level, face)
                    .expect("complete mip image");
                copy_blocks(&mut encoder, source, target, level, face);
            }
        }
        self.canvas.queue.submit([encoder.finish()]);
        self.textures.insert(id, assembled);
        Ok(())
    }

    fn stored_block_image(
        &self,
        id: WebGlTextureId,
        kind: TextureKind,
        level: u32,
        layer: u32,
    ) -> Option<&TextureObject> {
        let face = (kind == TextureKind::TextureCube).then_some(layer);
        if face.is_none() && level == 0 {
            self.textures.get(&id)
        } else {
            self.texture_levels
                .get(&id)?
                .get(&ImageAddress { level, face })
        }
    }
}

fn compressed_encoder(device: &wgpu::Device) -> wgpu::CommandEncoder {
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("WebGL assemble compressed mip chain"),
    })
}

fn copy_blocks(
    encoder: &mut wgpu::CommandEncoder,
    image: &TextureObject,
    target: &wgpu::Texture,
    level: u32,
    layer: u32,
) {
    let source = &image.gpu.as_ref().expect("complete mip image").texture;
    encoder.copy_texture_to_texture(
        source.as_image_copy(),
        wgpu::TexelCopyTextureInfo {
            mip_level: level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            ..target.as_image_copy()
        },
        wgpu::Extent3d {
            width: image.size.0.next_multiple_of(BLOCK_SIDE),
            height: image.size.1.next_multiple_of(BLOCK_SIDE),
            depth_or_array_layers: image.depth_or_layers,
        },
    );
}
