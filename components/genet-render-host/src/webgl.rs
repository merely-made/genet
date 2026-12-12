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

use std::collections::{HashMap, HashSet};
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

type Registry = Arc<Mutex<HashMap<u64, RegisteredContext>>>;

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
            contexts: Arc::new(Mutex::new(HashMap::new())),
            unmasked_renderer: None,
        }
    }

    /// Use the adapter that actually owns the device, including on recovery.
    pub fn from_core(core: &crate::RenderCore) -> Self {
        let mut host = Self::new(core.device().clone(), core.queue().clone());
        host.downlevel = core.renderer().wgpu_device.core.adapter.get_downlevel_capabilities().flags;
        host
    }

    /// Aggregate live WebGL buffer and texture limit across this host's contexts.
    pub fn set_webgl_memory_limit(&self, bytes: u64) {
        self.device.set_limit(bytes);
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
        let mut context =
            WebGlContext::create(self.device.clone(), self.queue.clone(), request).ok()?.with_adapter_flags(self.downlevel);
        if let Some((vendor, renderer)) = &self.unmasked_renderer {
            context = context.with_unmasked_renderer(vendor.clone(), renderer.clone());
        }
        let context = Arc::new(Mutex::new(context));
        // Scene keys can survive device replacement in retained documents.
        // Never allocate a previous device's key to a new drawing buffer.
        let key = crate::next_texture_key();
        self.contexts.lock().expect("WebGL registry lock").insert(
            key,
            RegisteredContext {
                context: context.clone(),
                content_generation: Arc::new(AtomicU64::new(0)),
            },
        );
        Some(NativeWebGl {
            context,
            external_key: key,
            registry: self.contexts.clone(),
        })
    }

    /// Context handlers retaining the host device.
    pub fn live_contexts(&self) -> usize {
        self.contexts.lock().expect("WebGL registry lock").len()
    }
}

/// The WebGL images staged into one renderer. Each renderer needs its own
/// set so two placements of a document cannot retire each other's images.
#[derive(Default)]
pub struct WebGlImages {
    staged: HashSet<netrender::ImageKey>,
}

impl WebGlImages {
    /// Number of images staged in this renderer for the current document.
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    /// Retire the texture views registered with this renderer before detaching it.
    pub fn clear(&mut self, renderer: &netrender::Renderer) {
        for key in self.staged.drain() {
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
                        .get(&key)
                        .cloned()
                        .map(|context| (netrender::external_image_key(key), context))
                })
                .collect()
        };
        let mut desired = HashSet::new();
        for (image_key, registered) in live {
            let mut context = registered.context.lock().expect("WebGL context lock");
            let Some((drawing_buffer, updated)) = context.present_drawing_buffer() else {
                continue;
            };
            if updated {
                registered.content_generation.fetch_add(1, Ordering::Relaxed);
            }
            let alpha = match drawing_buffer.alpha_mode {
                webgl_wgpu::CanvasAlphaMode::Straight => netrender::SourceAlpha::Straight,
                _ => netrender::SourceAlpha::Premultiplied,
            };
            renderer.stage_external_image(
                image_key,
                &drawing_buffer.create_view(),
                [drawing_buffer.size.0, drawing_buffer.size.1],
                alpha,
                registered.content_generation.load(Ordering::Relaxed),
            );
            desired.insert(image_key);
        }
        for stale in self.staged.difference(&desired) {
            renderer.unregister_external_image(*stale);
        }
        self.staged = desired;
        Ok(())
    }
}
