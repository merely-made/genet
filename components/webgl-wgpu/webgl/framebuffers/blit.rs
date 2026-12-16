// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use wgpu::{TextureAspect, TextureDimension, TextureUsages};

use super::targets::DepthStencilImage;
use super::*;

mod pipeline;
mod rect;

use pipeline::{Destination, Image, Plane, Transfer};
use rect::BlitRect;

const COLOR_BIT: u32 = 0x4000;
const DEPTH_BIT: u32 = 0x0100;
const STENCIL_BIT: u32 = 0x0400;
const NEAREST: u32 = 0x2600;
const LINEAR: u32 = 0x2601;

impl WebGlContext {
    pub(super) fn blit_framebuffer(
        &mut self,
        source_rect: [i32; 4],
        destination_rect: [i32; 4],
        mask: u32,
        filter: u32,
    ) -> Result<(), WebGlError> {
        use WebGlError::{
            InvalidEnum, InvalidFramebufferOperation, InvalidOperation, InvalidValue,
        };
        let linear = match filter {
            NEAREST => false,
            LINEAR => true,
            _ => return Err(InvalidEnum),
        };
        if mask & !(COLOR_BIT | DEPTH_BIT | STENCIL_BIT) != 0 {
            return Err(InvalidValue);
        }
        if linear && mask & (DEPTH_BIT | STENCIL_BIT) != 0 {
            return Err(InvalidOperation);
        }
        if self.read_framebuffer_status() != WebGlFramebufferStatus::Complete
            || self.current_framebuffer_status() != WebGlFramebufferStatus::Complete
        {
            return Err(InvalidFramebufferOperation);
        }
        let resolve = self.framebuffer_sample_count(self.read_framebuffer) > 1;
        if self.framebuffer_sample_count(self.bound_framebuffer) > 1
            || (resolve && source_rect != destination_rect)
        {
            return Err(InvalidOperation);
        }

        let Some(extent) = self.framebuffer_extent() else {
            return Ok(());
        };
        let scissor = self.draw_scissor(extent);
        let clip = |source_size, destination_size| {
            BlitRect::clipped(
                source_rect,
                destination_rect,
                (source_size, self.read_framebuffer.is_some()),
                (destination_size, self.bound_framebuffer.is_some()),
                scissor,
            )
        };
        let colors: Vec<_> = if mask & COLOR_BIT != 0 {
            (0..self.color_slot_limit())
                .filter_map(|slot| self.draw_color_attachment(slot))
                .collect()
        } else {
            Vec::new()
        };
        let mut transfers = Vec::new();
        for color in &colors {
            let input = self.read_color_attachment().ok_or(InvalidOperation)?;
            let source: Image<'_> = (&input).into();
            let destination = Destination::Color(color);
            let plane = Plane::color(source.texture.format()).ok_or(InvalidOperation)?;
            if Plane::color(color.texture.format()) != Some(plane)
                || (linear && plane != Plane::Float)
                || (resolve
                    && (plane != Plane::Float || input.internal_format != color.internal_format))
            {
                return Err(InvalidOperation);
            }
            validate_images(source, destination.image(), plane)?;
            if let Some(rect) = clip(source.size, color.size) {
                transfers.push(Transfer {
                    source,
                    destination,
                    plane,
                    rect,
                    linear: linear && !resolve,
                });
            }
        }

        let depth_stencil_output = self.depth_stencil_image(self.bound_framebuffer);
        let depth_stencil_input = self.depth_stencil_image(self.read_framebuffer);
        if let Some(output) = &depth_stencil_output {
            for (plane, bit, exists) in [
                (Plane::Depth, DEPTH_BIT, output.depth),
                (Plane::Stencil, STENCIL_BIT, output.stencil),
            ] {
                if mask & bit == 0 || !exists {
                    continue;
                }
                let input = depth_stencil_input
                    .as_ref()
                    .filter(|image| {
                        if plane == Plane::Depth {
                            image.depth
                        } else {
                            image.stencil
                        }
                    })
                    .ok_or(InvalidOperation)?;
                let source: Image<'_> = input.into();
                let destination = Destination::DepthStencil(output);
                validate_images(source, destination.image(), plane)?;
                if let Some(rect) = clip(source.size, output.size) {
                    transfers.push(Transfer {
                        source,
                        destination,
                        plane,
                        rect,
                        linear,
                    });
                }
            }
        }
        if transfers.is_empty() {
            return Ok(());
        }

        // All selected images are validated before recording any writes.
        let device = &self.canvas.device;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("WebGL framebuffer blit"),
        });
        let writes_color = transfers
            .iter()
            .any(|transfer| matches!(transfer.destination, Destination::Color(_)));
        for transfer in transfers {
            if needs_slice_snapshot(transfer.source, transfer.destination.image()) {
                let staging = snapshot_slice(device, &mut encoder, transfer.source)?;
                let staged = Transfer {
                    source: Image {
                        texture: &staging,
                        level: 0,
                        layer: 0,
                        ..transfer.source
                    },
                    ..transfer
                };
                staged.encode(device, &mut encoder)?;
            } else {
                transfer.encode(device, &mut encoder)?;
            }
        }
        self.canvas.queue.submit([encoder.finish()]);
        if writes_color {
            self.mark_canvas_drawn();
        } else {
            self.finished = false;
        }
        Ok(())
    }
}

fn validate_images(
    source: Image<'_>,
    destination: Image<'_>,
    plane: Plane,
) -> Result<(), WebGlError> {
    let (src, dst) = (source.texture, destination.texture);
    let aspect = plane.aspect();
    let equivalent_aspects = aspect == TextureAspect::All
        || src.format().aspect_specific_format(aspect)
            == dst.format().aspect_specific_format(aspect);
    if !equivalent_aspects
        || !src.usage().contains(TextureUsages::TEXTURE_BINDING)
        || !dst.usage().contains(TextureUsages::RENDER_ATTACHMENT)
        || dst.sample_count() != 1
        || (src == dst && source.level == destination.level && source.layer == destination.layer)
        || (needs_slice_snapshot(source, destination)
            && !src.usage().contains(TextureUsages::COPY_SRC))
    {
        return Err(WebGlError::InvalidOperation);
    }
    Ok(())
}

fn needs_slice_snapshot(source: Image<'_>, destination: Image<'_>) -> bool {
    source.texture == destination.texture
        && source.level == destination.level
        && source.texture.dimension() == TextureDimension::D3
}

fn snapshot_slice(
    device: &crate::WebGlDevice,
    encoder: &mut wgpu::CommandEncoder,
    source: Image<'_>,
) -> Result<allocation::Texture, WebGlError> {
    // A native sampled 3D view binds the entire mip, not just its selected
    // layer. Snapshot one slice to a disjoint resource before rendering back
    // into that mip (the same individual GL slice was rejected earlier).
    let size = wgpu::Extent3d {
        width: source.size.0,
        height: source.size.1,
        depth_or_array_layers: 1,
    };
    let staging = allocation::texture(
        device,
        &wgpu::TextureDescriptor {
            label: Some("WebGL framebuffer blit source slice"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: source.texture.format(),
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    )?;
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: source.texture,
            mip_level: source.level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: source.layer,
            },
            aspect: TextureAspect::All,
        },
        staging.as_image_copy(),
        size,
    );
    Ok(staging)
}
