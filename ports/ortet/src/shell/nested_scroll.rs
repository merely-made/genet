// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use genet_documents::NestedScrollPaint;
use netrender::{Renderer, Scene, SceneOp, Transform};

struct RegisteredScrollport {
    scene: Scene,
    id: u64,
    transform_id: usize,
}

#[derive(Default)]
pub(super) struct NestedScrollFragment {
    generation: Option<u64>,
    entry: Option<RegisteredScrollport>,
    translations: u64,
}

impl NestedScrollFragment {
    pub(super) fn clear(&mut self, renderer: Option<&Renderer>) {
        if let Some(entry) = self.entry.take()
            && let Some(renderer) = renderer
        {
            renderer.remove_fragment(entry.id);
        }
        self.generation = None;
    }

    pub(super) fn translations(&self) -> u64 {
        self.translations
    }

    pub(super) fn scene(
        &mut self,
        renderer: &Renderer,
        paint: NestedScrollPaint<'_>,
        (x, y): (f32, f32),
    ) -> Option<Scene> {
        let generation = paint.generation();
        if self.generation != Some(generation) {
            let updated = paint.lower().and_then(|(mut scene, fragment, index)| {
                let SceneOp::Fragment(placement) = &mut scene.ops[index] else {
                    return None;
                };
                let id = if let Some(entry) = &self.entry {
                    renderer.try_update_fragment(entry.id, fragment).ok()?;
                    entry.id
                } else {
                    renderer.try_register_fragment(fragment).ok()?
                };
                placement.id = id;
                let transform_id = placement.transform_id as usize;
                Some(RegisteredScrollport {
                    scene,
                    id,
                    transform_id,
                })
            });
            if updated.is_none() {
                self.clear(Some(renderer));
            } else {
                self.translations += 1;
            }
            self.entry = updated;
            self.generation = Some(generation);
        }
        let entry = self.entry.as_ref()?;
        let mut scene = entry.scene.clone();
        scene.transforms[entry.transform_id] = Transform::translate_2d(-x, -y);
        Some(scene)
    }
}
