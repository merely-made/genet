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

#[derive(Clone)]
pub struct WebGlHost {
    device: webgl_wgpu::WebGlDevice,
    queue: wgpu::Queue,
    contexts: Registry,
    downlevel: wgpu::DownlevelFlags,
    unmasked_renderer: Option<(String, String)>,
}

impl WebGlHost {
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

    pub fn set_webgl_memory_limit(&self, bytes: u64) {
        self.device.set_limit(bytes);
    }

    pub fn set_webgl_context_limit(&self, limit: usize) {
        let mut registry = self.contexts.lock().expect("WebGL registry lock");
        registry.limit = limit;
        registry.trim();
    }

    pub fn with_unmasked_renderer(mut self, vendor: String, renderer: String) -> Self {
        self.unmasked_renderer = Some((vendor, renderer));
        self
    }

    pub fn create_handler(&self, request: ContextRequest) -> Option<Box<dyn WebGlHandler>> {
        self.make_handler(request)
            .map(|handler| Box::new(handler) as Box<dyn WebGlHandler>)
    }

    pub fn matches_device(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        &*self.device == device && &self.queue == queue
    }

    fn make_handler(&self, request: ContextRequest) -> Option<NativeWebGl> {
        let mut registry = self.contexts.lock().expect("WebGL registry lock");
        if registry.limit == 0 {
            return None;
        }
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

    pub fn live_contexts(&self) -> usize {
        self.contexts
            .lock()
            .expect("WebGL registry lock")
            .live
            .len()
    }
}

#[derive(Default)]
pub struct WebGlImages {
    staged: HashMap<netrender::ImageKey, webgl_wgpu::StagedCanvasView>,
}

impl WebGlImages {
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    pub fn clear(&mut self, renderer: &netrender::Renderer) {
        for (key, _view) in self.staged.drain() {
            renderer.unregister_external_image(key);
        }
    }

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
