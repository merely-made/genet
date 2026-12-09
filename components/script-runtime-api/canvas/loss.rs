// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Device loss for GPU-backed canvases (R4). A lost context drops its
//! drawing and reads transparent black; script hears `contextlost`, and
//! unless it cancels the event the context gets a fresh bitmap once the
//! device is back, then `contextrestored`, each in a later task.

use super::{CanvasRegistry, admissible};
use genet_canvas2d::{CanvasBackendPolicy, make_surface};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Loss {
    #[default]
    Live,
    Lost,
    /// Script let the context restore; waiting for a bitmap.
    Restoring,
}

impl CanvasRegistry {
    /// Contexts newly lost, and contexts newly restored.
    pub(crate) fn poll_loss(&mut self) -> (Vec<u32>, Vec<u32>) {
        let (policy, gpu) = (self.policy, self.gpu.clone());
        let (mut lost, mut restored) = (Vec::new(), Vec::new());
        for (id, entry) in &mut self.entries {
            match entry.loss {
                Loss::Live if entry.context.lost() => {
                    // "Reset the rendering context to its default state."
                    entry.context.reset();
                    entry.loss = Loss::Lost;
                    lost.push(*id);
                },
                Loss::Restoring => {
                    let (width, height) = entry.context.size();
                    // Wait for the GPU while the policy wants it; a CPU
                    // bitmap is a valid backing store otherwise.
                    let factory = gpu.as_deref().filter(|_| entry.gpu);
                    let surface = if policy == CanvasBackendPolicy::PreferGpu {
                        factory.and_then(|f| f.gpu(width, height))
                    } else {
                        admissible(width, height)
                            .then(|| make_surface(policy, None, width, height))
                            .flatten()
                    };
                    if let Some(surface) = surface {
                        entry.context.replace_surface(Some(surface));
                        entry.bitmap = None;
                        entry.loss = Loss::Live;
                        restored.push(*id);
                    }
                },
                _ => {},
            }
        }
        if !lost.is_empty() || !restored.is_empty() {
            self.generation = self.generation.wrapping_add(1);
        }
        (lost, restored)
    }

    fn request_restore(&mut self, id: u32) {
        if let Some(entry) = self.entries.get_mut(&id) {
            if entry.loss == Loss::Lost {
                entry.loss = Loss::Restoring;
            }
        }
    }
}

/// `__canvas2dRestore(id)`: the `contextlost` event was not cancelled.
pub(crate) struct Restore;

impl<E: ScriptEngine> NativeFn<E> for Restore {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let id = cx.value_to_number(&value)?;
        if let (Some(host), true) = (
            crate::dom::adoption::current_host(cx),
            id.is_finite() && id >= 0.0,
        ) {
            host.borrow_mut().canvas.request_restore(id as u32);
        }
        Ok(cx.undefined())
    }
}

impl<E: ScriptEngine> crate::Runtime<E> {
    /// Deliver canvas context loss and restoration as tasks: a task per
    /// lost or restored context, in each realm that has some.
    pub fn pump_canvas_loss(&mut self) -> usize {
        let mut realms = vec![(self.top_realm(), self.host.clone())];
        realms.extend(self.child_hosts());
        let mut work = 0;
        for (realm, host) in realms {
            let (lost, restored) = host.borrow_mut().canvas.poll_loss();
            if lost.is_empty() && restored.is_empty() {
                continue;
            }
            work += lost.len() + restored.len();
            let list = |ids: &[u32]| ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            let source = format!(
                "globalThis.__canvas2dLoss && __canvas2dLoss([{}], [{}])",
                list(&lost),
                list(&restored)
            );
            let _ = self.eval_in_realm(realm, &source);
        }
        if work > 0 {
            self.perform_microtask_checkpoint();
        }
        work
    }
}
