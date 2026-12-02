// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use genet_documents::RootScrollPaint;
use netrender::{Renderer, Scene, SceneOp, SceneRect, Transform};

#[derive(Default)]
pub(super) struct RootScrollFragment {
    generation: Option<u64>,
    entry: Option<(u64, Option<SceneRect>)>,
    translations: u64,
}

impl RootScrollFragment {
    pub(super) fn clear(&mut self, renderer: Option<&Renderer>) {
        if let Some((id, _)) = self.entry.take()
            && let Some(renderer) = renderer
        {
            renderer.remove_fragment(id);
        }
        self.generation = None;
    }

    pub(super) fn translations(&self) -> u64 {
        self.translations
    }

    pub(super) fn scene(
        &mut self,
        renderer: &Renderer,
        paint: RootScrollPaint<'_>,
        (x, y): (f32, f32),
        (width, height): (u32, u32),
    ) -> Option<Scene> {
        let generation = paint.generation();
        if self.generation != Some(generation) {
            self.translations += 1;
            let updated = paint.lower().and_then(|(canvas, fragment)| {
                let id = if let Some((id, _)) = self.entry {
                    renderer.try_update_fragment(id, fragment).ok()?;
                    id
                } else {
                    renderer.try_register_fragment(fragment).ok()?
                };
                Some((id, canvas))
            });
            if updated.is_none() {
                self.clear(Some(renderer));
            }
            self.entry = updated;
            self.generation = Some(generation);
        }

        let (id, canvas) = self.entry.as_ref()?;
        let mut scene = Scene::new(width, height);
        if let Some(canvas) = canvas {
            scene.ops.push(SceneOp::Rect(canvas.clone()));
        }
        scene.place_fragment(*id, Transform::translate_2d(-x, -y));
        Some(scene)
    }
}
