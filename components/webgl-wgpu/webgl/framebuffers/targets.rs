// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) struct DepthStencilImage<'a> {
    pub texture: &'a wgpu::Texture,
    pub size: (u32, u32),
    pub level: u32,
    pub layer: u32,
    pub depth: bool,
    pub stencil: bool,
    attachment_view: Option<&'a wgpu::TextureView>,
}

impl DepthStencilImage<'_> {
    pub(super) fn view(&self) -> wgpu::TextureView {
        self.attachment_view.cloned().unwrap_or_else(|| {
            image_view(self.texture, self.level, self.layer, wgpu::TextureAspect::All)
        })
    }
}

impl WebGlContext {
    pub(super) fn framebuffer_status(
        &self,
        id: Option<WebGlFramebufferId>,
    ) -> WebGlFramebufferStatus {
        let Some(id) = id else {
            return WebGlFramebufferStatus::Complete;
        };
        let Some(framebuffer) = self.framebuffers.get(&id) else {
            return WebGlFramebufferStatus::IncompleteAttachment;
        };
        use WebGlFramebufferStatus::*;
        if framebuffer.attachments().next().is_none() {
            return IncompleteMissingAttachment;
        }
        for (index, color) in framebuffer.colors.iter().enumerate() {
            if let Some(color) = color
                && framebuffer.colors[..index].contains(&Some(*color))
            {
                return Unsupported;
            }
        }
        match self.profile {
            Profile::WebGl1
                if [framebuffer.depth, framebuffer.stencil, framebuffer.combined]
                    .into_iter()
                    .flatten()
                    .count()
                    > 1 =>
            {
                return Unsupported;
            },
            Profile::WebGl2
                if framebuffer
                    .depth
                    .zip(framebuffer.stencil)
                    .is_some_and(|(d, s)| d != s) =>
            {
                return Unsupported;
            },
            _ => {},
        }
        let mut first_size = None;
        let mut first_sample_count = None;
        let mut volume_depth = None;
        let mut array_layers = None;
        let colors = framebuffer.colors.iter().copied().map(|color| (color, false, false));
        let depth_stencil = [
            (framebuffer.depth, true, false), (framebuffer.stencil, false, true),
            (framebuffer.combined, true, true),
        ];
        for (attachment, depth, stencil) in colors.chain(depth_stencil) {
            let Some(attachment) = attachment else {
                continue;
            };
            let (size, sample_count) = match attachment {
                FramebufferAttachment::Texture(texture) => {
                    if !self.attachment_mip_complete(texture.id, texture.kind, texture.level as u32)
                    {
                        return IncompleteAttachment;
                    }
                    let Some(image) = self.texture_attachment(texture) else {
                        return IncompleteAttachment;
                    };
                    let format = image.texture.format();
                    if super::super::formats::FloatPrecision::for_storage(format).is_some()
                        && !image.texture.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
                    {
                        return IncompleteAttachment;
                    }
                    if (depth && !format.has_depth_aspect())
                        || (stencil && !format.has_stencil_aspect())
                        || (!depth && !stencil && format.is_depth_stencil_format())
                    {
                        return IncompleteAttachment;
                    }
                    if self.profile == Profile::WebGl1
                        && ((depth && format.has_stencil_aspect() != stencil)
                            || (stencil && format.has_depth_aspect() != depth))
                    {
                        return IncompleteAttachment;
                    }
                    let volume_extent = match texture.kind {
                        TextureKind::Texture3D => Some((
                            &mut volume_depth,
                            (image.texture.depth_or_array_layers() >> image.level).max(1),
                        )),
                        TextureKind::Texture2DArray => {
                            Some((&mut array_layers, image.texture.depth_or_array_layers()))
                        },
                        _ => None,
                    };
                    if let Some((first, layers)) = volume_extent
                        && first.replace(layers).is_some_and(|old| old != layers)
                    {
                        return IncompleteDimensions;
                    }
                    (image.size, image.texture.sample_count())
                },
                FramebufferAttachment::Renderbuffer(id) => {
                    let Some(image) = self
                        .renderbuffer_image(id)
                        .filter(|image| image.backing.is_some())
                    else {
                        return IncompleteAttachment;
                    };
                    if (depth && !image.format.has_depth())
                        || (stencil && !image.format.has_stencil())
                        || (!depth && !stencil && !image.format.has_color())
                    {
                        return IncompleteAttachment;
                    }
                    if self.profile == Profile::WebGl1
                        && ((depth && image.format.has_stencil() != stencil)
                            || (stencil && image.format.has_depth() != depth))
                    {
                        return IncompleteAttachment;
                    }
                    (image.size, image.samples.max(1))
                },
            };
            if first_size.replace(size).is_some_and(|first| size != first) {
                return IncompleteDimensions;
            }
            if first_sample_count
                .replace(sample_count)
                .is_some_and(|first| sample_count != first)
            {
                return IncompleteMultisample;
            }
        }
        let selected = framebuffer.buffers.draw.iter().enumerate()
            .filter(|&(_, enabled)| *enabled)
            .filter_map(|(index, _)| self.color_attachment(Some(id), index));
        let mut bytes_per_sample = 0_u32;
        for color in selected {
            let format = color.texture.format();
            let (Some(cost), Some(alignment)) =
                (format.target_pixel_byte_cost(), format.target_component_alignment())
            else {
                return Unsupported;
            };
            bytes_per_sample = bytes_per_sample.next_multiple_of(alignment) + cost;
        }
        if bytes_per_sample > self.canvas.device.limits().max_color_attachment_bytes_per_sample {
            return Unsupported;
        }
        Complete
    }

    pub(in crate::webgl) fn current_framebuffer_status(&self) -> WebGlFramebufferStatus {
        self.framebuffer_status(self.bound_framebuffer)
    }

    pub(in crate::webgl) fn read_framebuffer_status(&self) -> WebGlFramebufferStatus {
        self.framebuffer_status(self.read_framebuffer)
    }

    pub(in crate::webgl) fn framebuffer_sample_count(&self, id: Option<WebGlFramebufferId>) -> u32 {
        let first = id
            .and_then(|id| self.framebuffers.get(&id))
            .and_then(|fbo| fbo.attachments().next());
        match first {
            Some(FramebufferAttachment::Renderbuffer(id)) => {
                self.renderbuffer_image(id)
                    .map_or(1, |image| image.samples.max(1))
            },
            // Texture images and the default drawing buffer use one native sample.
            _ => 1,
        }
    }

    pub(in crate::webgl) fn color_attachment(
        &self,
        id: Option<WebGlFramebufferId>,
        index: usize,
    ) -> Option<ColorAttachment<'_>> {
        let Some(framebuffer) = id else {
            let output = self.canvas.output.as_ref()?;
            return (index == 0).then_some(ColorAttachment {
                texture: &output.texture,
                size: output.size,
                level: 0,
                layer: 0,
                row: None,
                internal_format: if self.context_options.alpha { 0x8058 } else { 0x8051 },
                implicit_alpha: !self.context_options.alpha,
            });
        };
        match self.framebuffers.get(&framebuffer)?.color(index)? {
            FramebufferAttachment::Texture(attachment) => self
                .texture_attachment(attachment)
                .filter(|image| !image.texture.format().is_depth_stencil_format()),
            FramebufferAttachment::Renderbuffer(id) => {
                let renderbuffer = self.renderbuffer_image(id)?;
                let (texture, _) = renderbuffer.backing.as_ref()?;
                Some(ColorAttachment {
                    texture,
                    size: renderbuffer.size,
                    level: 0,
                    layer: 0,
                    row: formats::sized_format(renderbuffer.format.internal),
                    internal_format: renderbuffer.format.internal,
                    implicit_alpha: renderbuffer.format.bits[3] == 0,
                })
            },
        }
    }

    pub(in crate::webgl) fn framebuffer_extent(&self) -> Option<(u32, u32)> {
        let Some(id) = self.bound_framebuffer else {
            return Some(self.canvas.output.as_ref()?.size);
        };
        match self.framebuffers.get(&id)?.attachments().next()? {
            FramebufferAttachment::Texture(attachment) => Some(self.texture_attachment(attachment)?.size),
            FramebufferAttachment::Renderbuffer(id) => Some(self.renderbuffer_image(id)?.size),
        }
    }

    pub(in crate::webgl) fn current_depth_stencil_target(&self) -> Option<DepthStencilTarget> {
        let image = self.depth_stencil_image(self.bound_framebuffer)?;
        Some(DepthStencilTarget {
            view: image.view(),
            format: image.texture.format(),
            size: image.size,
            depth: image.depth,
            stencil: image.stencil,
            sample_count: image.texture.sample_count(),
        })
    }

    pub(super) fn depth_stencil_image(
        &self,
        framebuffer: Option<WebGlFramebufferId>,
    ) -> Option<DepthStencilImage<'_>> {
        let Some(id) = framebuffer else {
            let image = self.canvas.depth.as_ref()?;
            return Some(DepthStencilImage {
                texture: &image.texture,
                attachment_view: Some(&image.view),
                size: self.canvas.output.as_ref()?.size,
                level: 0,
                layer: 0,
                depth: self.canvas.has_depth(),
                stencil: self.canvas.has_stencil(),
            });
        };
        let fbo = self.framebuffers.get(&id)?;
        let depth = fbo.depth.or(fbo.combined);
        let stencil = fbo.stencil.or(fbo.combined);
        let (texture, size, level, layer, attachment_view) = match depth.or(stencil)? {
            FramebufferAttachment::Renderbuffer(id) => {
                let image = self.renderbuffer_image(id)?;
                let (texture, view) = image.backing.as_ref()?;
                (&**texture, image.size, 0, 0, Some(view))
            },
            FramebufferAttachment::Texture(attachment) => {
                let image = self.texture_attachment(attachment)?;
                if !image.texture.format().is_depth_stencil_format() {
                    return None;
                }
                (image.texture, image.size, image.level, image.layer, None)
            },
        };
        let format = texture.format();
        Some(DepthStencilImage {
            texture,
            attachment_view,
            size,
            level,
            layer,
            depth: depth.is_some() && format.has_depth_aspect(),
            stencil: stencil.is_some() && format.has_stencil_aspect(),
        })
    }
}
