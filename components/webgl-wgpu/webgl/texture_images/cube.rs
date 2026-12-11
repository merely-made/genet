// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl WebGlContext {
    pub(super) fn refresh_mutable_cube_base(
        &mut self,
        id: WebGlTextureId,
        level: u32,
        changed_face: Option<u32>,
    ) -> Result<(), WebGlError> {
        let Some(changed_face) = changed_face.filter(|_| level == 0) else {
            return Ok(());
        };
        let Some(images) = self.texture_levels.get(&id) else {
            // Immutable and typed compatibility cubes write their layers directly.
            return Ok(());
        };
        let faces = (0..6)
            .map(|face| {
                images.get(&ImageAddress {
                    level: 0,
                    face: Some(face),
                })
            })
            .collect::<Option<Vec<_>>>();
        let Some(faces) = faces else {
            self.textures.remove(&id);
            return Ok(());
        };
        let first = faces[0];
        if first.row.is_depth() {
            // Depth faces remain authoritative when rendered through an FBO;
            // resolve their entire sample view at draw time instead.
            self.textures.remove(&id);
            return Ok(());
        }
        if faces
            .iter()
            .any(|face| !matches_cube_base(face, first) || face.gpu.is_none())
        {
            self.textures.remove(&id);
            return Ok(());
        }

        let size = wgpu::Extent3d {
            width: first.size.0,
            height: first.size.1,
            depth_or_array_layers: 1,
        };
        let old = self
            .textures
            .get(&id)
            .filter(|cube| cube.kind == TextureKind::TextureCube && matches_cube_base(cube, first))
            .and_then(|cube| cube.gpu.as_ref());
        if let Some(cube) = old {
            copy_cube_layers(
                &self.canvas.device,
                &self.canvas.queue,
                &cube.texture,
                size,
                [(changed_face, faces[changed_face as usize])],
            );
            return Ok(());
        }

        let image = self.allocate_image(
            first.row,
            TextureKind::TextureCube,
            [size.width, size.height],
            0,
            false,
        )?;
        let destination = &image
            .gpu
            .as_ref()
            .expect("complete cube has positive dimensions")
            .texture;
        copy_cube_layers(
            &self.canvas.device,
            &self.canvas.queue,
            destination,
            size,
            faces
                .into_iter()
                .enumerate()
                .map(|(face, image)| (face as u32, image)),
        );
        self.textures.insert(id, image);
        Ok(())
    }
}

fn matches_cube_base(a: &TextureObject, b: &TextureObject) -> bool {
    a.size == b.size && a.row.same_cube_format(b.row)
}

fn copy_cube_layers<'a>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    destination: &wgpu::Texture,
    size: wgpu::Extent3d,
    faces: impl IntoIterator<Item = (u32, &'a TextureObject)>,
) {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("WebGL assemble complete cube-map base"),
    });
    for (face, image) in faces {
        let source = &image
            .gpu
            .as_ref()
            .expect("complete cube has each face")
            .texture;
        encoder.copy_texture_to_texture(
            source.as_image_copy(),
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                ..destination.as_image_copy()
            },
            size,
        );
    }
    queue.submit([encoder.finish()]);
}
