// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Native WebGL contexts backed by a document host's existing render device.
//!
//! A [`WebGlHost`] is document-host state, rather than a global GPU helper:
//! every context it mints uses the exact `wgpu::Device` and `Queue` from the
//! current `RenderCore`.  The registry retains only live default-framebuffer
//! contexts.  A handler has a stable key for its lifetime; resize replaces the
//! backing texture in-place and drop removes the key.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use script_runtime_api::WebGlHandler;
use webgl_api::ContextRequest;
use webgl_wgpu::WebGlContext;

mod handler;
use handler::NativeWebGl;
#[cfg(test)]
mod tests;

type Context = Arc<Mutex<WebGlContext>>;

#[derive(Clone)]
struct RegisteredContext {
    context: Context,
    content_generation: Arc<AtomicU64>,
}

type Registry = Arc<Mutex<ContextRegistry>>;

struct ContextRegistry {
    live: HashMap<u64, RegisteredContext>,
    // Oldest first. Only script work changes this order; compositing and
    // polling for eviction must not keep an idle page alive indefinitely.
    order: VecDeque<u64>,
    limit: usize,
}

impl ContextRegistry {
    fn touch(&mut self, key: u64) {
        if self.order.back() != Some(&key) && self.live.contains_key(&key) {
            self.order.retain(|&candidate| candidate != key);
            self.order.push_back(key);
        }
    }

    fn remove(&mut self, key: u64) {
        if self.live.remove(&key).is_some() {
            self.order.retain(|&candidate| candidate != key);
        }
    }

    fn evict_oldest(&mut self) {
        let key = self.order.pop_front().expect("nonempty context registry");
        let entry = self.live.remove(&key).expect("registered context");
        entry
            .context
            .lock()
            .expect("WebGL context lock")
            .lose_context();
    }

    fn trim(&mut self) {
        while self.live.len() > self.limit {
            self.evict_oldest();
        }
    }
}

/// Same-device WebGL factory and live default-framebuffer registry.
#[derive(Clone)]
pub struct WebGlHost {
    device: webgl_wgpu::WebGlDevice,
    queue: wgpu::Queue,
    contexts: Registry,
    downlevel: wgpu::DownlevelFlags,
    unmasked_renderer: Option<(String, String)>,
}

impl WebGlHost {
    /// Build from the `RenderCore` device before a scripted document is
    /// spawned.  This must not create a second wgpu device.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            device: device.into(),
            downlevel: wgpu::DownlevelFlags::empty(),
            queue,
            contexts: Arc::new(Mutex::new(ContextRegistry {
                live: HashMap::new(),
                order: VecDeque::new(),
                limit: 16,
            })),
            unmasked_renderer: None,
        }
    }

    /// Use the adapter that actually owns the device, including on recovery.
    pub fn from_core(core: &crate::RenderCore) -> Self {
        let mut host = Self::new(core.device().clone(), core.queue().clone());
        host.downlevel = core
            .renderer()
            .wgpu_device
            .core
            .adapter
            .get_downlevel_capabilities()
            .flags;
        host
    }

    /// Aggregate live WebGL buffer and texture limit across this host's contexts.
    pub fn set_webgl_memory_limit(&self, bytes: u64) {
        self.device.set_limit(bytes);
    }

    /// Shared by clones. Lowering the cap immediately loses least-recently
    /// used contexts; zero disables admission until the cap is raised.
    pub fn set_webgl_context_limit(&self, limit: usize) {
        let mut registry = self.contexts.lock().expect("WebGL registry lock");
        registry.limit = limit;
        registry.trim();
    }

    /// Opt into revealing the given renderer identity to page scripts.
    pub fn with_unmasked_renderer(mut self, vendor: String, renderer: String) -> Self {
        self.unmasked_renderer = Some((vendor, renderer));
        self
    }

    /// Create a script handler and register its default framebuffer.
    pub fn create_handler(&self, request: ContextRequest) -> Option<Box<dyn WebGlHandler>> {
        self.make_handler(request)
            .map(|handler| Box::new(handler) as Box<dyn WebGlHandler>)
    }

    /// Whether these handles belong to the device that owns the contexts.
    pub fn matches_device(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        &*self.device == device && &self.queue == queue
    }

    fn make_handler(&self, request: ContextRequest) -> Option<NativeWebGl> {
        let mut registry = self.contexts.lock().expect("WebGL registry lock");
        if registry.limit == 0 {
            return None;
        }
        // Prefer creating before eviction: a refused request should not lose
        // a working context. If the budget holds exactly N, release the LRU
        // first only when its reclaimable bytes make this request fit.
        if registry.live.len() == registry.limit {
            let oldest = registry.order[0];
            let mut context = registry.live[&oldest]
                .context
                .lock()
                .expect("WebGL context lock");
            if context.replacement_needs_eviction(request) {
                context.lose_context();
                drop(context);
                registry.remove(oldest);
            }
        }
        let mut context = WebGlContext::create(self.device.clone(), self.queue.clone(), request)
            .ok()?
            .with_adapter_flags(self.downlevel);
        if let Some((vendor, renderer)) = &self.unmasked_renderer {
            context = context.with_unmasked_renderer(vendor.clone(), renderer.clone());
        }
        let context = Arc::new(Mutex::new(context));
        // Scene keys can survive device replacement in retained documents.
        // Never allocate a previous device's key to a new drawing buffer.
        let key = crate::next_texture_key();
        registry.live.insert(
            key,
            RegisteredContext {
                context: context.clone(),
                content_generation: Arc::new(AtomicU64::new(0)),
            },
        );
        registry.order.push_back(key);
        registry.trim();
        Some(NativeWebGl {
            context,
            external_key: key,
            registry: self.contexts.clone(),
        })
    }

    /// Context handlers retaining the host device.
    pub fn live_contexts(&self) -> usize {
        self.contexts
            .lock()
            .expect("WebGL registry lock")
            .live
            .len()
    }
}

/// The WebGL images staged into one renderer. Each renderer needs its own
/// set so two placements of a document cannot retire each other's images.
#[derive(Default)]
pub struct WebGlImages {
    staged: HashMap<netrender::ImageKey, webgl_wgpu::StagedCanvasView>,
}

impl WebGlImages {
    /// Number of images staged in this renderer for the current document.
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    /// Retire the texture views registered with this renderer before detaching it.
    pub fn clear(&mut self, renderer: &netrender::Renderer) {
        for (key, _view) in self.staged.drain() {
            renderer.unregister_external_image(key);
        }
    }

    /// Refresh the trusted images for this frame and retire absent images.
    ///
    /// # Errors
    ///
    /// Returns an error if the renderer and WebGL host use different devices
    /// or queues. Replace this state when replacing the renderer.
    pub fn sync(
        &mut self,
        host: &WebGlHost,
        renderer: &netrender::Renderer,
        keys: impl IntoIterator<Item = u64>,
    ) -> Result<(), &'static str> {
        let core = &renderer.wgpu_device.core;
        if !host.matches_device(&core.device, &core.queue) {
            return Err("WebGL images belong to a different render device");
        }
        let live: Vec<_> = {
            let registry = host.contexts.lock().expect("WebGL registry lock");
            keys.into_iter()
                .filter_map(|key| {
                    registry
                        .live
                        .get(&key)
                        .cloned()
                        .map(|context| (netrender::external_image_key(key), context))
                })
                .collect()
        };
        let mut desired = HashMap::new();
        for (image_key, registered) in live {
            let mut context = registered.context.lock().expect("WebGL context lock");
            let Some((drawing_buffer, updated)) = context.present_drawing_buffer() else {
                continue;
            };
            if updated {
                registered
                    .content_generation
                    .fetch_add(1, Ordering::Relaxed);
            }
            let alpha = match drawing_buffer.alpha_mode {
                webgl_wgpu::CanvasAlphaMode::Straight => netrender::SourceAlpha::Straight,
                _ => netrender::SourceAlpha::Premultiplied,
            };
            let view = drawing_buffer.staged_view();
            renderer.stage_external_image(
                image_key,
                view.view(),
                [drawing_buffer.size.0, drawing_buffer.size.1],
                alpha,
                registered.content_generation.load(Ordering::Relaxed),
            );
            desired.insert(image_key, view);
        }
        for stale in self.staged.keys().filter(|key| !desired.contains_key(*key)) {
            renderer.unregister_external_image(*stale);
        }
        self.staged = desired;
        Ok(())
    }
}
