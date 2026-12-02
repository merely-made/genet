// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{LiveryPaintList, NestedScrollSlot};
use netrender::{Scene, SceneClip, SceneFragment, SceneOp};
use paint_list_api::{LayoutPoint, PaintCmd, PaintList, RetainedFragmentRef};
use paint_list_render::translate_paint_cmd_stream;

use super::LiveryDocumentSession;

/// Canonical contents of an overflow:auto scrollport and its surrounding paint.
pub struct NestedScrollPaint<'a> {
    list: &'a LiveryPaintList,
    slot: NestedScrollSlot,
}

impl NestedScrollPaint<'_> {
    pub fn generation(&self) -> u64 {
        self.list.generation_id()
    }

    /// Return the stationary scene with a placement marker, the content
    /// fragment, and the marker's operation index.
    pub fn lower(self) -> Option<(Scene, SceneFragment, usize)> {
        let list = self.list;
        let commands = list.commands();
        let range = self.slot.replacement_range();
        let contents = commands.get(self.slot.contents_range())?;
        if !list.images().is_empty() || contents.is_empty() {
            return None;
        }
        let translate = |commands| {
            let translated =
                translate_paint_cmd_stream(list.viewport(), commands, list.fonts(), &[]).ok()?;
            if !translated.external_textures.is_empty() || !translated.box_shadow_masks.is_empty() {
                return None;
            }
            Some(translated.scene)
        };
        let fragment = translate(contents)?;
        if fragment.ops.iter().any(is_scope) {
            return None;
        }

        let before = commands.get(..range.start)?;
        let after = commands.get(range.end..)?;
        let mut outer = Vec::with_capacity(before.len() + 1 + after.len());
        outer.extend_from_slice(before);
        outer.push(PaintCmd::PlaceRetainedFragment(RetainedFragmentRef {
            id: 0,
            origin: LayoutPoint::new(0.0, 0.0),
        }));
        outer.extend_from_slice(after);
        let scene = translate(&outer)?;
        // A scroller that paints through multiple stacking phases can have
        // several clip/scroll scopes. Admit one untransformed rectangular
        // clip around this placement, with ordinary draws on either side.
        let mut scopes = scene.ops.iter().enumerate().filter(|(_, op)| is_scope(op));
        let Some((_, SceneOp::PushLayer(clip))) = scopes.next() else {
            return None;
        };
        let Some((index, SceneOp::Fragment(_))) = scopes.next() else {
            return None;
        };
        if !matches!(clip.clip, SceneClip::Rect { .. })
            || !clip.filters.is_empty()
            || clip.backdrop_filter.is_some()
            || clip.alpha != 1.0
            || !matches!(scopes.next(), Some((_, SceneOp::PopLayer)))
            || scopes.next().is_some()
            || scene.transforms.len() != 2
        {
            return None;
        }
        Some((scene, SceneFragment::from_scene(fragment), index))
    }
}

fn is_scope(op: &SceneOp) -> bool {
    matches!(
        op,
        SceneOp::PushLayer(_) | SceneOp::PopLayer | SceneOp::Fragment(_)
    )
}

impl LiveryDocumentSession {
    /// Try one nested scrollport while the outer document is stationary.
    pub fn retained_nested_frame(
        &mut self,
        width: u32,
        height: u32,
        place: impl FnOnce(NestedScrollPaint<'_>, (f32, f32)) -> Option<Scene>,
    ) -> Option<Scene> {
        if !self.can_retain_scroll_paint() {
            return None;
        }
        let (css_width, css_height) = self.css_viewport(width, height);
        let scene =
            self.doc
                .with_nested_scroll_paint(css_width, css_height, |list, slot, offset| {
                    place(NestedScrollPaint { list, slot }, offset)
                })?;
        self.last_error = None;
        self.text_input_zoom = Some(1.0);
        Some(scene)
    }
}
