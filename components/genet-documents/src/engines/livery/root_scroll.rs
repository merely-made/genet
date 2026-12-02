// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use genet_livery::LiveryPaintList;
use netrender::{Scene, SceneFragment, SceneOp, SceneRect};
use paint_list_api::PaintList;

use super::LiveryDocumentSession;

/// Canonical Livery paint for a native host that owns a fragment registry.
pub struct RootScrollPaint<'a>(&'a LiveryPaintList);

impl RootScrollPaint<'_> {
    /// Paint generation within the current document session.
    pub fn generation(&self) -> u64 {
        self.0.generation_id()
    }

    /// Translate the document into a viewport fill and a scrollable fragment.
    /// This first slice admits ordinary draws with local transforms. Layers
    /// and image resources use the standard flat frame path.
    pub fn lower(self) -> Option<(Option<SceneRect>, SceneFragment)> {
        if !self.0.images().is_empty() {
            return None;
        }
        let translated = paint_list_render::translate_live_paint_list(self.0).ok()?;
        let mut scene = translated.scene;
        if !translated.external_textures.is_empty()
            || !translated.box_shadow_masks.is_empty()
            || scene.ops.iter().any(|op| {
                matches!(
                    op,
                    SceneOp::PushLayer(_) | SceneOp::PopLayer | SceneOp::Fragment(_)
                )
            })
        {
            return None;
        }
        let canvas = if self.0.has_canvas_color() {
            if !matches!(scene.ops.first(), Some(SceneOp::Rect(_))) {
                return None;
            }
            let SceneOp::Rect(rect) = scene.ops.remove(0) else {
                unreachable!()
            };
            Some(rect)
        } else {
            None
        };
        Some((canvas, SceneFragment::from_scene(scene)))
    }
}

impl LiveryDocumentSession {
    /// Try a root-scroll frame through the host's fragment registry. The
    /// offset is in CSS pixels. A refused placement uses the ordinary frame.
    pub fn retained_root_frame(
        &mut self,
        width: u32,
        height: u32,
        place: impl FnOnce(RootScrollPaint<'_>, (f32, f32)) -> Option<Scene>,
    ) -> Option<Scene> {
        if !self.can_retain_scroll_paint() {
            return None;
        }
        let (css_width, css_height) = self.css_viewport(width, height);
        let (paint, scroll) = self.doc.canonical_paint(css_width, css_height).ok()?;
        let scene = place(RootScrollPaint(paint), scroll)?;
        self.last_error = None;
        self.text_input_zoom = Some(1.0);
        Some(scene)
    }

    pub(super) fn can_retain_scroll_paint(&mut self) -> bool {
        self.zoom() == 1.0
            && self.frames.is_empty()
            && self.pending_fragment.is_none()
            && self.doc.text_selection().is_none()
            && self.editor.is_none()
            && self.focused_node.is_none()
            && self.validation_notice.get_mut().is_none()
    }
}
