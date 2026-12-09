// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use genet_documents::{NestedScrollPaint, RootScrollPaint};
use genet_render_host::{
    CoreGeneration, RasterizeFailure, RecoveryStatus, RecoverySubscription, RenderCore,
    SharedRenderCore,
};
use genet_winit_host::SurfaceHost;
use netrender::{ColorLoad, Scene};
use winit::window::Window;

use super::nested_scroll::NestedScrollFragment;
use super::root_scroll::RootScrollFragment;

#[cfg(feature = "scripted")]
use genet_render_host::canvas2d::{Canvas2dGpuHost, Canvas2dGpuSlot, Canvas2dImages};
#[cfg(feature = "scripted")]
use genet_render_host::webgl::{WebGlHost, WebGlImages};

#[cfg(feature = "scripted")]
pub(super) type WebGlSlot = Arc<std::sync::Mutex<Option<WebGlHost>>>;

/// The device-backed script graphics a document gets: WebGL always, GPU
/// 2D canvases when configured.
#[cfg(feature = "scripted")]
#[derive(Clone)]
pub(super) struct GraphicsSlots {
    pub webgl: WebGlSlot,
    pub canvas2d: Option<Canvas2dGpuSlot>,
}

struct ViewportTarget {
    generation: CoreGeneration,
    view: wgpu::TextureView,
}

/// Owns the window's same-device render target and swapchain attachment.
pub(super) struct Presenter {
    #[cfg(feature = "scripted")]
    restore_webgl: bool,
    recovery: Arc<SharedRenderCore>,
    subscription: Option<RecoverySubscription>,
    surface: Option<SurfaceHost>,
    target: Option<ViewportTarget>,
    allocations: u64,
    root_scroll: RootScrollFragment,
    nested_scroll: NestedScrollFragment,
    #[cfg(feature = "scripted")]
    webgl: WebGlSlot,
    #[cfg(feature = "scripted")]
    webgl_images: WebGlImages,
    #[cfg(feature = "scripted")]
    canvas2d: Canvas2dGpuSlot,
    #[cfg(feature = "scripted")]
    canvas2d_images: Canvas2dImages,
}

impl Presenter {
    pub(super) fn new(core: Arc<RenderCore>) -> Self {
        Self {
            #[cfg(feature = "scripted")]
            restore_webgl: false,
            recovery: core.shared_recovery(),
            subscription: None,
            surface: None,
            target: None,
            allocations: 0,
            root_scroll: RootScrollFragment::default(),
            nested_scroll: NestedScrollFragment::default(),
            #[cfg(feature = "scripted")]
            webgl: Arc::new(std::sync::Mutex::new(Some(WebGlHost::new(
                core.device().clone(),
                core.queue().clone(),
            )))),
            #[cfg(feature = "scripted")]
            webgl_images: WebGlImages::default(),
            #[cfg(feature = "scripted")]
            canvas2d: Canvas2dGpuSlot::new(Canvas2dGpuHost::new(
                core.device().clone(),
                core.queue().clone(),
            )),
            #[cfg(feature = "scripted")]
            canvas2d_images: Canvas2dImages::default(),
        }
    }

    pub(super) fn prepare(
        &mut self,
        window: &Arc<dyn Window>,
        width: u32,
        height: u32,
        #[cfg(feature = "scripted")] mut webgl_transition: impl FnMut(bool) -> Result<(), String>,
    ) -> Result<bool, String> {
        self.subscription.get_or_insert_with(|| {
            let window = Arc::clone(window);
            self.recovery
                .subscribe(Arc::new(move || window.request_redraw()))
        });
        let mut status = self.recovery.status();
        if let RecoveryStatus::Waiting { loss, .. } = status {
            self.target = None;
            let renderer = self.surface.as_ref().map(SurfaceHost::renderer);
            self.root_scroll.clear(renderer);
            self.nested_scroll.clear(renderer);
            self.detach_surface();
            #[cfg(feature = "scripted")]
            {
                // GPU canvases report loss to script on its next pump.
                self.canvas2d.lose();
                let old = self.webgl.lock().expect("Ortet WebGL slot").take();
                if let Some(old) = old {
                    webgl_transition(false)?;
                    debug_assert_eq!(old.live_contexts(), 0);
                    self.restore_webgl = true;
                }
            }
            let subscription = self.subscription.as_ref().expect("installed recovery subscription");
            self.recovery.acknowledge_detached(subscription, loss.generation);
            status = self.recovery.recover();
            #[cfg(feature = "scripted")]
            if self.restore_webgl && matches!(status, RecoveryStatus::Ready { .. }) {
                // Deliver restoration on a later shell task than the loss event.
                window.request_redraw();
                return Ok(false);
            }
        }
        match status {
            RecoveryStatus::Ready { .. } => {
                if self.surface.is_none() {
                    let Ok(core) = self.recovery.current() else {
                        return Ok(false); // The subscription wakes on a new loss.
                    };
                    let surface = SurfaceHost::from_shared_core(
                        Arc::clone(window),
                        width,
                        height,
                        Arc::clone(&core),
                    );
                    if core.device_failure().is_some() {
                        return Ok(false);
                    }
                    self.surface = Some(surface?);
                    #[cfg(feature = "scripted")]
                    self.webgl
                        .lock()
                        .expect("Ortet WebGL slot")
                        .get_or_insert_with(|| {
                            WebGlHost::new(core.device().clone(), core.queue().clone())
                        });
                    #[cfg(feature = "scripted")]
                    if self.canvas2d.host().is_none() {
                        self.canvas2d.restore(Canvas2dGpuHost::new(
                            core.device().clone(),
                            core.queue().clone(),
                        ));
                    }
                }
                #[cfg(feature = "scripted")]
                if self.restore_webgl {
                    webgl_transition(true)?;
                    self.restore_webgl = false;
                }
                Ok(true)
            },
            RecoveryStatus::Waiting { .. } | RecoveryStatus::Recovering { .. } => Ok(false),
            RecoveryStatus::Failed { error, .. } => {
                Err(format!("could not recover Ortet's render device: {error}"))
            },
            RecoveryStatus::SurfaceUnavailable { error, .. } => Err(error),
        }
    }

    pub(super) fn resize(&mut self, width: u32, height: u32) {
        if let Some(surface) = &mut self.surface {
            surface.resize(width, height);
        }
    }

    pub(super) fn detach_surface(&mut self) {
        #[cfg(feature = "scripted")]
        if let Some(surface) = &self.surface {
            self.webgl_images.clear(surface.renderer());
            self.canvas2d_images.clear(surface.renderer());
        }
        self.surface = None;
    }

    pub(super) fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    pub(super) fn clear_retained_paint(&mut self) {
        let core = self.recovery.current().ok();
        let renderer = self
            .surface
            .as_ref()
            .map(SurfaceHost::renderer)
            .or_else(|| core.as_ref().map(|core| core.renderer()));
        self.root_scroll.clear(renderer);
        self.nested_scroll.clear(renderer);
    }

    pub(super) fn retained_root_scene(
        &mut self,
        paint: RootScrollPaint<'_>,
        scroll: (f32, f32),
        size: (u32, u32),
    ) -> Option<Scene> {
        self.root_scroll
            .scene(self.surface.as_ref()?.renderer(), paint, scroll, size)
    }

    pub(super) fn retained_nested_scene(
        &mut self,
        paint: NestedScrollPaint<'_>,
        scroll: (f32, f32),
    ) -> Option<Scene> {
        self.nested_scroll
            .scene(self.surface.as_ref()?.renderer(), paint, scroll)
    }

    pub(super) fn nested_paint_translations(&self) -> u64 {
        self.nested_scroll.translations()
    }

    pub(super) fn root_paint_translations(&self) -> u64 {
        self.root_scroll.translations()
    }

    pub(super) fn fragment_lowers(&self) -> Option<u64> {
        self.recovery
            .current()
            .ok()?
            .renderer()
            .fragment_lower_count()
    }

    pub(super) fn surface(&self) -> &SurfaceHost {
        self.surface.as_ref().expect("prepared Ortet surface")
    }

    pub(super) fn view(&self) -> &wgpu::TextureView {
        &self.target.as_ref().expect("rasterized Ortet target").view
    }

    pub(super) fn allocations(&self) -> u64 {
        self.allocations
    }

    pub(super) fn rasterize(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<(), RasterizeFailure> {
        let core = self
            .surface
            .as_ref()
            .expect("prepared Ortet surface")
            .core();
        if let Some(loss) = core.device_failure() {
            return Err(RasterizeFailure::DeviceLost(loss));
        }
        let generation = core.generation();
        if self.target.as_ref().is_none_or(|target| {
            let texture = target.view.texture();
            target.generation != generation
                || (texture.width(), texture.height()) != (width, height)
        }) {
            let (_, view) = core.scene_target(width, height);
            self.target = Some(ViewportTarget { generation, view });
            self.allocations += 1;
        }
        core.rasterize_scaled_into(
            scene,
            self.view(),
            ColorLoad::Clear(wgpu::Color::WHITE),
            scale,
        )
    }

    #[cfg(feature = "scripted")]
    pub(super) fn webgl(&self) -> WebGlSlot {
        self.webgl.clone()
    }

    #[cfg(feature = "scripted")]
    pub(super) fn graphics(&self, canvas_gpu: bool) -> GraphicsSlots {
        GraphicsSlots {
            webgl: self.webgl.clone(),
            canvas2d: canvas_gpu.then(|| self.canvas2d.clone()),
        }
    }

    /// Stage the frame's external textures: WebGL drawing buffers and GPU
    /// 2D canvases, whose recorded batches draw here (R11).
    #[cfg(feature = "scripted")]
    pub(super) fn stage_webgl(
        &mut self,
        keys: impl IntoIterator<Item = u64>,
    ) -> Result<(), &'static str> {
        let keys: Vec<u64> = keys.into_iter().collect();
        let renderer = self
            .surface
            .as_ref()
            .expect("prepared Ortet surface")
            .renderer();
        let webgl = self.webgl.lock().expect("Ortet WebGL slot");
        self.webgl_images.sync(
            webgl.as_ref().expect("prepared WebGL host"),
            renderer,
            keys.iter().copied(),
        )?;
        match self.canvas2d.host() {
            Some(host) => self.canvas2d_images.sync(&host, renderer, keys),
            None => Ok(()),
        }
    }
}
