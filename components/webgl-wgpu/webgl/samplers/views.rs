// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::framebuffers::FramebufferAttachment;
use std::cell::RefCell;

// One texture may simultaneously be bound through a mip and a non-mip
// sampler. Keep both ranges, including depth projections. Base/max-level
// changes invalidate old ranges so edits cannot build an unbounded history.
type RangeKey = (wgpu::TextureViewDimension, u32, u32, bool);

#[derive(Default)]
pub(in crate::webgl) struct SamplingViews {
    views: RefCell<HashMap<WebGlTextureId, HashMap<RangeKey, allocation::View>>>,
}

impl SamplingViews {
    pub(super) fn resolve(
        &self,
        id: WebGlTextureId,
        key: RangeKey,
        build: impl FnOnce() -> Result<allocation::View, WebGlError>,
    ) -> Result<Option<allocation::View>, WebGlError> {
        if let Some(view) = self
            .views
            .borrow()
            .get(&id)
            .and_then(|ranges| ranges.get(&key))
        {
            return Ok(Some(view.clone()));
        }
        let view = build()?;
        self.views
            .borrow_mut()
            .entry(id)
            .or_default()
            .insert(key, view.clone());
        Ok(Some(view))
    }

    pub(in crate::webgl) fn invalidate(&self, id: WebGlTextureId) {
        self.views.borrow_mut().remove(&id);
    }
}

impl WebGlContext {
    pub(in crate::webgl) fn texture_for_write(
        &self,
        kind: TextureKind,
    ) -> Result<WebGlTextureId, WebGlError> {
        let id = self.bound_image_texture(kind)?;
        self.sampling_views.invalidate(id);
        Ok(id)
    }

    pub(in crate::webgl) fn invalidate_draw_images(&self) {
        if self.feedback.discard {
            return;
        }
        self.invalidate_framebuffer_images();
    }

    pub(in crate::webgl) fn invalidate_framebuffer_images(&self) {
        if let Some(fbo) = self
            .bound_framebuffer
            .and_then(|id| self.framebuffers.get(&id))
        {
            for attachment in fbo.attachments() {
                if let FramebufferAttachment::Texture(texture) = attachment {
                    self.sampling_views.invalidate(texture.id);
                }
            }
        }
    }
}
