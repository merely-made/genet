// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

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
        for (attachment, depth, stencil) in [
            (framebuffer.color, false, false),
            (framebuffer.depth, true, false),
            (framebuffer.stencil, false, true),
            (framebuffer.combined, true, true),
        ] {
            let Some(attachment) = attachment else {
                continue;
            };
            let size = match attachment {
                FramebufferAttachment::Texture(texture) => {
                    let Some(image) = self.texture_attachment(texture) else {
                        return IncompleteAttachment;
                    };
                    let format = image.texture.format();
                    if (depth && !format.has_depth_aspect())
                        || (stencil && !format.has_stencil_aspect())
                        || (!depth && !stencil && format.is_depth_stencil_format())
                    {
                        return IncompleteAttachment;
                    }
                    image.size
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
                    image.size
                },
            };
            if first_size.replace(size).is_some_and(|first| size != first) {
                return IncompleteDimensions;
            }
        }
        Complete
    }

    pub(in crate::webgl) fn current_framebuffer_status(&self) -> WebGlFramebufferStatus {
        self.framebuffer_status(self.bound_framebuffer)
    }

    pub(in crate::webgl) fn read_framebuffer_status(&self) -> WebGlFramebufferStatus {
        self.framebuffer_status(self.read_framebuffer)
    }

    pub(in crate::webgl) fn color_attachment(
        &self,
        id: Option<WebGlFramebufferId>,
    ) -> Option<ColorAttachment<'_>> {
        let Some(framebuffer) = id else {
            return Some(ColorAttachment {
                texture: &self.canvas.output.texture,
                size: self.canvas.output.size,
                level: 0,
                layer: 0,
                row: None,
                implicit_alpha: false,
            });
        };
        match self.framebuffers.get(&framebuffer)?.color? {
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
                    implicit_alpha: renderbuffer.format.bits[3] == 0,
                })
            },
        }
    }

    pub(in crate::webgl) fn current_color_target_view(&self) -> Option<ColorTarget> {
        self.color_attachment(self.bound_framebuffer)
            .map(|color| color.view())
    }

    pub(in crate::webgl) fn current_depth_stencil_target(&self) -> Option<DepthStencilTarget> {
        let Some(id) = self.bound_framebuffer else {
            return Some(DepthStencilTarget {
                view: self.canvas.depth_view()?.clone(),
                format: self.canvas.depth_format()?,
                size: self.canvas.output.size,
                depth: self.canvas.has_depth(),
                stencil: self.canvas.has_stencil(),
            });
        };
        let fbo = self.framebuffers.get(&id)?;
        let depth = fbo.depth.or(fbo.combined);
        let stencil = fbo.stencil.or(fbo.combined);
        let (view, format, size) = match depth.or(stencil)? {
            FramebufferAttachment::Renderbuffer(id) => {
                let image = self.renderbuffer_image(id)?;
                (image.backing.as_ref()?.1.clone(), image.format.storage, image.size)
            },
            FramebufferAttachment::Texture(attachment) => {
                let image = self.texture_attachment(attachment)?;
                let format = image.texture.format();
                if !format.is_depth_stencil_format() {
                    return None;
                }
                let view = image.texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_mip_level: image.level,
                    mip_level_count: Some(1),
                    base_array_layer: image.layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                });
                (view, format, image.size)
            },
        };
        Some(DepthStencilTarget {
            view,
            format,
            size,
            depth: depth.is_some() && format.has_depth_aspect(),
            stencil: stencil.is_some() && format.has_stencil_aspect(),
        })
    }
}
