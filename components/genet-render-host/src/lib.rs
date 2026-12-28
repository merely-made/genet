#![cfg_attr(not(feature = "classic-vello"), allow(unreachable_code, unused_variables))]

use netrender::{ColorLoad, NetrenderOptions, Renderer, Scene};
#[cfg(all(not(target_arch = "wasm32"), feature = "native-webgl"))]
pub mod webgl;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-canvas2d"))]
pub mod canvas2d;

#[cfg(all(
    not(target_arch = "wasm32"),
    any(feature = "native-webgl", feature = "native-canvas2d")
))]
pub(crate) fn next_texture_key() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
pub use netrender::profiling::ThreadCpuStamp as NativeThreadCpuStamp;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Weak};
#[cfg(test)]
use std::time::Duration;

#[cfg(target_arch = "wasm32")]
mod browser_frame;
#[cfg(target_arch = "wasm32")]
pub use browser_frame::{AcceptedBrowserFrame, BrowserFrameCommands, BrowserFrameStartError, BrowserFrameSubmission, PendingBrowserFrame, RendererAccess};

#[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
mod browser_surface_readback;
#[cfg(any(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"),
          all(test, feature = "browser-surface-readback-diagnostics")))]
mod surface_capture_layout;
#[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
pub use browser_surface_readback::{AcquiredSurfaceFrame, AcquiredSurfaceMetadata, AcceptedSurfaceReadback,
    BrowserFrameScopeObservation,BrowserFrameQualityObservation,
    PendingSurfaceReadback, SurfaceCaptureCancellation, SurfaceCaptureConfiguration, SurfaceCapturePreparation, SurfaceCaptureFrameIdentity,
    SurfaceReadbackFailure};
#[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
pub use surface_capture_layout::{SurfaceCaptureBudget, SurfaceCaptureLayout, SurfaceCaptureLimit, SurfaceCaptureReservation};

#[cfg(not(target_arch = "wasm32"))]
mod native_frame;
#[cfg(not(target_arch = "wasm32"))]
mod native_raster_reuse;
#[cfg(not(target_arch = "wasm32"))]
pub use native_frame::{
    AcceptedNativeFrame, NativeFrameStartError, NativeFrameSubmission, NativeFrameTiming,
    NativeFrameWaiter, PendingNativeFrame, NativeWorkerAttribution, NativeWorkSpan,
};

mod readback;
mod recovery;
pub use recovery::{
    AsyncReplacementFactory, CoreGeneration, DeviceLossMonitor, DeviceLossNotice,
    PendingReplacement, RecoveryStatus, RecoverySubscription, ReplacementCompletionError,
    ReplacementExpiry, ReplacementFactory, ReplacementFuture, SharedRenderCore,
};

#[derive(Clone, Debug)]
pub enum RasterizeFailure {
    DeviceLost(DeviceLossNotice),
    ProviderError(Arc<netrender::VelloError>),
    SourceError(String),
}
impl std::fmt::Display for RasterizeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DeviceLost(loss) => write!(f, "rasterization refused: DeviceLost({loss:?})"),
            Self::ProviderError(error) => {
                write!(
                    f,
                    "rasterization refused: {}",
                    with_its_causes(error.as_ref())
                )
            },
            Self::SourceError(error) => write!(f, "frame source refused: {error}"),
        }
    }
}
impl std::error::Error for RasterizeFailure {}

/// Vello only says that wgpu refused. Why is in the causes, and wgpu repeats some of them itself.
fn with_its_causes(error: &(dyn std::error::Error + 'static)) -> String {
    let mut said = error.to_string();
    let causes = std::iter::successors(error.source(), |cause| cause.source());
    for cause in causes.map(ToString::to_string) {
        if !said.contains(&cause) {
            said = format!("{said}: {cause}");
        }
    }
    said
}

#[cfg(not(target_arch = "wasm32"))]
struct ScopedRasterResult {
    result: Result<(wgpu::Texture, wgpu::TextureView), RasterizeFailure>,
    #[cfg(test)]
    captured_scope_error: Option<Arc<netrender::VelloError>>,
    #[cfg(test)]
    scope_pending: bool,
}

pub enum SurfaceAcquire {
    Frame(wgpu::SurfaceTexture),
    SurfaceLost,
    Reconfigured,
    Unavailable { reason: String },
    DeviceLost(DeviceLossNotice),
}

#[derive(Clone, Copy)]
struct CoreBootRecipe {
    apply_limit_buckets: bool,
    tile_cache_size: Option<u32>,
    enable_vello: bool,
    enable_tile_dirty_overlay: bool,
    tile_dirty_overlay_window_frames: u32,
    backends: Option<wgpu::Backends>,
    optional_features: wgpu::Features,
}

fn webgl_optional_features() -> wgpu::Features {
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-webgl"))]
    {
        webgl_wgpu::extension_device_features() | wgpu::Features::DEPTH32FLOAT_STENCIL8
    }
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "native-webgl")))]
    {
        wgpu::Features::empty()
    }
}
impl CoreBootRecipe {
    fn from_options(o: &NetrenderOptions) -> Self {
        Self {
            apply_limit_buckets: o.apply_limit_buckets,
            tile_cache_size: o.tile_cache_size,
            enable_vello: o.enable_vello,
            enable_tile_dirty_overlay: o.enable_tile_dirty_overlay,
            tile_dirty_overlay_window_frames: o.tile_dirty_overlay_window_frames,
            backends: o.backends,
            optional_features: o.optional_features,
        }
    }
    fn options(self) -> NetrenderOptions {
        NetrenderOptions {
            apply_limit_buckets: self.apply_limit_buckets,
            tile_cache_size: self.tile_cache_size,
            enable_vello: self.enable_vello,
            enable_tile_dirty_overlay: self.enable_tile_dirty_overlay,
            tile_dirty_overlay_window_frames: self.tile_dirty_overlay_window_frames,
            backends: self.backends,
            optional_features: self.optional_features,
        }
    }
}

#[derive(Default)]
struct CaptureMasterCompositor {
    master: Option<wgpu::Texture>,
}

impl netrender::Compositor for CaptureMasterCompositor {
    fn declare_surface(&mut self, _key: netrender::SurfaceKey, _world_bounds: [f32; 4]) {}
    fn destroy_surface(&mut self, _key: netrender::SurfaceKey) {}

    fn present_frame(&mut self, frame: netrender::PresentedFrame<'_>) {
        self.master = Some(frame.master.clone());
    }
}

pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub use readback::{PendingRgbaReadback, ReadbackFailure};

impl RgbaFrame {
    pub fn digest(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in &self.rgba {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    pub fn is_blank(&self) -> bool {
        self.rgba.chunks_exact(4).all(|pixel| pixel[3] == 0)
    }
}

#[cfg(test)]
mod rgba_frame_tests {
    use super::RgbaFrame;

    #[test]
    fn transparent_frames_are_blank_but_opaque_black_is_content() {
        let transparent = RgbaFrame {
            width: 1,
            height: 1,
            rgba: vec![12, 34, 56, 0],
        };
        assert!(transparent.is_blank());

        let black = RgbaFrame {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        };
        assert!(!black.is_blank());
        assert_ne!(black.digest(), transparent.digest());
    }
}

#[cfg(test)]
mod pending_readback_tests {
    use super::*;
    use std::time::Instant;

    fn write(core: &RenderCore, texture: &wgpu::Texture, width: u32, height: u32, color: [u8; 4]) {
        core.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &color.repeat((width * height) as usize),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    fn collect(pending: &mut PendingRgbaReadback) -> RgbaFrame {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let before = Instant::now();
            let result = pending.poll();
            assert!(
                before.elapsed() < Duration::from_millis(250),
                "a readback poll blocked"
            );
            if let Some(result) = result {
                return result.expect("capture maps successfully");
            }
            assert!(
                Instant::now() < deadline,
                "GPU readback exceeded five seconds"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn pending_capture_keeps_original_rows_while_shared_device_draws_again() {
        let core = RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(4),
            ..Default::default()
        })
        .expect("GPU adapter is required for the pending readback gate");
        let adapter = core.renderer.wgpu_device.core.adapter.get_info();
        eprintln!(
            "pending readback adapter: {} ({:?}, {:?})",
            adapter.name, adapter.backend, adapter.device_type
        );
        let (width, height) = (67, 3);
        let texture = core.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("pending RGBA readback regression"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write(&core, &texture, width, height, [18, 52, 86, 255]);
        let mut first = core.start_rgba8_readback(&texture, width, height).unwrap();
        write(&core, &texture, width, height, [32, 48, 32, 255]);
        let mut second = core.start_rgba8_readback(&texture, width, height).unwrap();
        let second_frame = collect(&mut second);
        let first_frame = collect(&mut first);
        assert_eq!(
            first_frame.rgba,
            [18, 52, 86, 255].repeat((width * height) as usize)
        );
        assert_eq!(
            second_frame.rgba,
            [32, 48, 32, 255].repeat((width * height) as usize)
        );
        assert!(!first_frame.is_blank());
        assert_ne!(first_frame.digest(), second_frame.digest());
        assert!(matches!(
            first.poll(),
            Some(Err(ReadbackFailure::AlreadyCollected))
        ));
        let cancelled = core.start_rgba8_readback(&texture, width, height).unwrap();
        drop(cancelled);
        let frame = core.read_rgba8_texture(&texture, width, height).unwrap();
        assert_eq!(frame.rgba, second_frame.rgba);
        assert!(
            core.start_rgba8_readback(&texture, u32::MAX, height)
                .is_err()
        );
    }
}

#[cfg(test)]
mod ordered_external_texture_tests {
    use super::*;

    const DIM: u32 = 64;

    #[test]
    fn composition_preserves_external_texture_scene_boundary() {
        let core = match RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(4),
            enable_vello: true,
            ..Default::default()
        }) {
            Ok(core) => core,
            Err(error) => {
                eprintln!("skipping GPU composition receipt: {error}");
                return;
            },
        };
        let source = core.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("ordered external composition source"),
            size: wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        core.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &source,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &vec![0_u8, 255, 0, 255].repeat(16 * 16),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16 * 4),
                rows_per_image: Some(16),
            },
            wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
        );
        let source_view = source.create_view(&wgpu::TextureViewDescriptor::default());
        let mut scene = Scene::new(DIM, DIM);
        scene.push_rect(0.0, 0.0, DIM as f32, DIM as f32, [1.0, 0.0, 0.0, 1.0]);
        scene.push_rect(24.0, 24.0, 40.0, 40.0, [0.0, 0.0, 1.0, 1.0]);
        let composites = [netrender::ExternalTextureComposite::new(
            &source_view,
            netrender::ExternalTexturePlacement::new([16.0, 16.0, 48.0, 48.0]),
        )
        .with_scene_op_boundary(1)];
        let (texture, _) = core.rasterize_scaled_with_external_textures(
            &scene,
            DIM,
            DIM,
            ColorLoad::Clear(wgpu::Color::TRANSPARENT),
            1.0,
            &composites,
        );
        let rgba = core
            .read_rgba8_texture(&texture, DIM, DIM)
            .expect("read ordered external composition");
        let pixel = |x: u32, y: u32| {
            let i = ((y * DIM + x) * 4) as usize;
            [
                rgba.rgba[i],
                rgba.rgba[i + 1],
                rgba.rgba[i + 2],
                rgba.rgba[i + 3],
            ]
        };
        assert_eq!(pixel(4, 4), [255, 0, 0, 255]);
        assert_eq!(pixel(20, 20), [0, 255, 0, 255]);
        assert_eq!(pixel(32, 32), [0, 0, 255, 255]);
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    #[test]
    fn a_refused_frame_says_what_wgpu_said() {
        let refused = |error| {
            let error = netrender::VelloError::WgpuErrorFromScope(error);
            RasterizeFailure::ProviderError(Arc::new(error)).to_string()
        };
        let full = refused(wgpu::Error::OutOfMemory {
            source: "no room for a texture".into(),
        });
        assert!(
            full.ends_with("Out of Memory: no room for a texture"),
            "{full}"
        );
        let wrong = refused(wgpu::Error::Validation {
            source: "it is too wide".into(),
            description: "Validation Error: it is too wide".into(),
        });
        assert_eq!(wrong.matches("too wide").count(), 1, "{wrong}");
    }
}

#[cfg(test)]
mod boot_feature_tests {
    use super::*;

    #[test]
    fn optional_features_reach_the_device_when_the_adapter_offers_them() {
        let wanted = wgpu::Features::TIMESTAMP_QUERY;
        let core = match RenderCore::boot(NetrenderOptions {
            optional_features: wanted,
            ..Default::default()
        }) {
            Ok(core) => core,
            Err(error) => {
                eprintln!("skipping GPU feature receipt: {error}");
                return;
            },
        };
        let offered = core
            .renderer()
            .wgpu_device
            .core
            .adapter
            .features()
            .contains(wanted);
        eprintln!("the adapter offers TIMESTAMP_QUERY: {offered}");
        assert_eq!(core.device().features().contains(wanted), offered);
    }
}

pub struct RenderCore {
    renderer: Renderer,
    #[cfg(not(feature = "classic-vello"))]
    unavailable: Unavailable,
    loss: Arc<DeviceLossMonitor>,
    recovery_owner: Mutex<Weak<SharedRenderCore>>,
    recipe: CoreBootRecipe,
    #[cfg(not(target_arch = "wasm32"))]
    native_frames: native_frame::NativeFrames,
    #[cfg(target_arch = "wasm32")]
    browser_frame_gate: Arc<browser_frame::FrameGate>,
}

#[cfg(all(not(feature = "classic-vello"), not(target_arch = "wasm32")))]
compile_error!("genet-render-host without `classic-vello` is only for wasm viewer artifacts that never boot classic Vello");

#[cfg(not(feature = "classic-vello"))]
enum Unavailable {}

#[cfg(not(feature = "classic-vello"))]
const CLASSIC_UNAVAILABLE: &str = "classic Vello is not compiled into this build";

impl RenderCore {
    #[cfg(not(feature = "classic-vello"))]
    #[inline(always)]
    fn unavailable(&self) -> ! {
        match self.unavailable {}
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn boot(options: NetrenderOptions) -> Result<Self, String> {
        #[cfg(not(feature = "classic-vello"))]
        return Err(CLASSIC_UNAVAILABLE.into());
        let needs = netrender::TenantNeeds {
            apply_limit_buckets: options.apply_limit_buckets,
            optional_features: options.optional_features | webgl_optional_features(),
            ..Default::default()
        };
        let handles = netrender::boot_shared(
            options
                .backends
                .or_else(wgpu::Backends::from_env)
                .unwrap_or_else(wgpu::Backends::all),
            None,
            &needs,
        )
        .map_err(|e| format!("netrender wgpu boot failed: {e}"))?;
        Self::from_handles(handles, options)
    }

    pub async fn boot_async(options: NetrenderOptions) -> Result<Self, String> {
        #[cfg(not(feature = "classic-vello"))]
        return Err(CLASSIC_UNAVAILABLE.into());
        let needs = netrender::TenantNeeds {
            apply_limit_buckets: options.apply_limit_buckets,
            optional_features: options.optional_features | webgl_optional_features(),
            ..Default::default()
        };
        let handles = netrender::boot_async_shared(
            options
                .backends
                .or_else(wgpu::Backends::from_env)
                .unwrap_or_else(wgpu::Backends::all),
            None,
            &needs,
        )
        .await
        .map_err(|e| format!("netrender wgpu boot failed: {e}"))?;
        Self::from_handles(handles, options)
    }

    pub fn from_wgpu_handles(
        handles: netrender::WgpuHandles,
        options: NetrenderOptions,
    ) -> Result<Self, String> {
        Self::from_handles(handles, options)
    }

    #[cfg(not(feature = "classic-vello"))]
    fn from_handles(
        _handles: netrender::WgpuHandles,
        _options: NetrenderOptions,
    ) -> Result<Self, String> {
        Err(CLASSIC_UNAVAILABLE.into())
    }

    #[cfg(feature = "classic-vello")]
    fn from_handles(
        handles: netrender::WgpuHandles,
        options: NetrenderOptions,
    ) -> Result<Self, String> {
        let recipe = CoreBootRecipe::from_options(&options);
        let renderer = netrender::create_netrender_instance(handles, options)
            .map_err(|e| format!("netrender init failed: {e:?}"))?;
        let generation = recovery::next_generation();
        let loss = Arc::new(DeviceLossMonitor::new(generation));
        let callback = loss.clone();
        renderer
            .wgpu_device
            .core
            .device
            .set_device_lost_callback(move |reason, message| {
                callback.notify_loss(DeviceLossNotice {
                    generation,
                    reason,
                    message,
                });
            });
        Ok(Self {
            renderer,
            loss,
            recovery_owner: Mutex::new(Weak::new()),
            recipe,
            #[cfg(not(target_arch = "wasm32"))]
            native_frames: native_frame::NativeFrames::default(),
            #[cfg(target_arch = "wasm32")]
            browser_frame_gate: Arc::new(browser_frame::FrameGate::default()),
        })
    }

    pub fn generation(&self) -> CoreGeneration {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        self.loss.generation
    }
    pub fn loss_notice(&self) -> Option<DeviceLossNotice> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        self.loss.notice()
    }
    pub fn device_failure(&self) -> Option<DeviceLossNotice> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        self.loss.pending_notice()
    }
    pub fn shared_recovery(self: &Arc<Self>) -> Arc<SharedRenderCore> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let recipe = self.recipe;
        #[cfg(not(target_arch = "wasm32"))]
        {
            SharedRenderCore::with_factory(
                self.clone(),
                Arc::new(move || Self::boot(recipe.options()).map(Arc::new)),
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            SharedRenderCore::with_async_factory(
                self.clone(),
                Arc::new(move || {
                    Box::pin(async move { Self::boot_async(recipe.options()).await.map(Arc::new) })
                }),
            )
        }
    }

    pub fn create_surface(
        &self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<WindowSurface, String> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        if let Some(loss) = self.device_failure() {
            return Err(format!("surface creation refused: DeviceLost({loss:?})"));
        }
        self.create_surface_with_transparency(target, width, height, false)
    }

    #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
    pub fn create_surface_for_readback_diagnostics(
        &self, target:impl Into<wgpu::SurfaceTarget<'static>>,width:u32,height:u32,
    ) -> Result<WindowSurface,String> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        if self.device().as_webgpu().is_none() { return Err("surface readback diagnostics requires actual WebGPU".into()); }
        let mut surface=self.create_surface(target,width,height)?;
        let advertised=surface.surface.get_capabilities(&self.renderer.wgpu_device.core.adapter).usages.bits();
        surface.surface_config.usage=wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        SurfaceCaptureConfiguration::from_window(advertised,&surface.surface_config)
            .map_err(|error|format!("surface capture configuration refused: {error:?}"))?;
        surface.readback_diagnostics=Some(advertised);
        surface.readback_configuration_pending.set(true);
        Ok(surface)
    }

    pub fn create_surface_with_transparency(
        &self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Result<WindowSurface, String> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        if let Some(loss) = self.device_failure() {
            return Err(format!("surface creation refused: DeviceLost({loss:?})"));
        }
        let core = &self.renderer.wgpu_device.core;
        let surface = core
            .instance
            .create_surface(target)
            .map_err(|e| format!("create_surface failed: {e}"))?;
        let caps = surface.get_capabilities(&core.adapter);
        if caps.formats.is_empty() || caps.alpha_modes.is_empty() {
            return Err("adapter offers no compatible surface format or alpha mode".into());
        }
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let alpha_mode = if transparent {
            [
                wgpu::CompositeAlphaMode::PreMultiplied,
                wgpu::CompositeAlphaMode::PostMultiplied,
                wgpu::CompositeAlphaMode::Inherit,
            ]
            .into_iter()
            .find(|candidate| caps.alpha_modes.contains(candidate))
            .ok_or_else(|| {
                format!(
                    "surface has no composited-alpha mode (reported {:?})",
                    caps.alpha_modes
                )
            })?
        } else {
            caps.alpha_modes[0]
        };
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&core.device, &surface_config);
        if let Some(loss) = self.device_failure() {
            return Err(format!(
                "surface configuration refused: DeviceLost({loss:?})"
            ));
        }
        Ok(WindowSurface {
            surface,
            surface_config,
            #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
            readback_diagnostics:None,
            #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
            readback_configuration_pending:std::cell::Cell::new(false),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn renderer(&self) -> &Renderer {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        &self.renderer
    }

    pub fn invalidate_surface(&self, surface: u64) -> bool {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        #[cfg(target_arch = "wasm32")]
        let _renderer_access = self.try_renderer().expect("checked renderer access refused");
        self.renderer.invalidate_surface_tiles(surface)
    }

    pub fn device(&self) -> &wgpu::Device {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        &self.renderer.wgpu_device.core.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        &self.renderer.wgpu_device.core.queue
    }

    pub fn read_rgba8_texture(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<RgbaFrame, String> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let mut pending = self.start_rgba8_readback(texture, width, height)?;
        pending
            .wait_for_completion()
            .map_err(|error| error.to_string())
    }

    pub fn start_rgba8_readback(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<PendingRgbaReadback, String> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let _operation = self
            .loss
            .begin_operation()
            .map_err(|loss| format!("readback refused: DeviceLost({loss:?})"))?;
        let width = width.max(1);
        let height = height.max(1);
        let unpadded = width
            .checked_mul(4)
            .ok_or("RGBA readback row size overflow")?;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded
            .div_ceil(align)
            .checked_mul(align)
            .ok_or("RGBA readback aligned row size overflow")?;
        let buffer = self.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("genet render host RGBA readback"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("genet render host RGBA readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = self.queue().submit(Some(encoder.finish()));
        let (send, mapped) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        Ok(PendingRgbaReadback::new(
            self.device().clone(),
            buffer,
            mapped,
            submission,
            width,
            height,
            padded,
            &self.loss,
        ))
    }

    pub fn rasterize(
        &self,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        self.rasterize_scaled(scene, w, h, clear, 1.0)
    }

    pub fn rasterize_for(
        &self,
        surface: u64,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        self.rasterize_scaled_for(surface, scene, w, h, clear, 1.0)
    }

    pub fn rasterize_scaled_for(
        &self,
        surface: u64,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        #[cfg(target_arch = "wasm32")]
        let _renderer_access = self.try_renderer().expect("checked renderer access refused");
        let (tex, view) = self.scene_target(w, h);
        self.renderer
            .render_vello_scaled_for(surface, scene, &view, clear, scale);
        self.log_raster_spans(w, h);
        (tex, view)
    }

    /// The first blocking raster on a native CPU adapter allows 30 seconds
    /// for shader startup. Set `GENET_SOFTWARE_RASTER_STARTUP_SECS` to a
    /// positive number of seconds to override it. Later waits allow five seconds.
    pub fn try_rasterize_scaled_for(
        &self,
        surface: u64,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
    ) -> Result<(wgpu::Texture, wgpu::TextureView), RasterizeFailure> {
        self.try_rasterize_scaled_for_reusing(surface, scene, w, h, clear, scale, None)
    }

    /// Like [`Self::try_rasterize_scaled_for`], but paints over `spare` when it fits. `spare`
    /// must come from an earlier call on this core, and nothing else may still show it.
    #[allow(clippy::too_many_arguments)]
    pub fn try_rasterize_scaled_for_reusing(
        &self,
        surface: u64,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
        spare: Option<(wgpu::Texture, wgpu::TextureView)>,
    ) -> Result<(wgpu::Texture, wgpu::TextureView), RasterizeFailure> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(loss) = self.device_failure() {
            return Err(RasterizeFailure::DeviceLost(loss));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _legacy_admission = self.native_frames.checked().map_err(|error| {
            self.device_failure()
                .map(RasterizeFailure::DeviceLost)
                .unwrap_or(error)
        })?;
        self.rasterize_scaled_for_admitted(surface, scene, w, h, clear, scale, spare, || {})
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_scaled_for_admitted(
        &self,
        surface: u64,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
        spare: Option<(wgpu::Texture, wgpu::TextureView)>,
        after_admission: impl FnOnce(),
    ) -> Result<(wgpu::Texture, wgpu::TextureView), RasterizeFailure> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.rasterize_scaled_for_scoped(
                surface,
                scene,
                w,
                h,
                clear,
                scale,
                spare,
                after_admission,
                || {},
            )
            .result
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _renderer_access = self.try_renderer()?;
            let _operation = self
                .loss
                .begin_operation()
                .map_err(RasterizeFailure::DeviceLost)?;
            let (texture, view) = self.frame_target(spare, w, h, &clear);
            after_admission();
            if let Some(loss) = self.device_failure() {
                return Err(RasterizeFailure::DeviceLost(loss));
            }
            let rendered = self
                .renderer
                .render_vello_scaled_for_checked(surface, scene, &view, clear, scale);
            if let Some(loss) = self.device_failure() {
                return Err(RasterizeFailure::DeviceLost(loss));
            }
            rendered.map_err(|error| RasterizeFailure::ProviderError(Arc::new(error)))?;
            self.log_raster_spans(w, h);
            Ok((texture, view))
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::too_many_arguments)]
    fn rasterize_scaled_for_scoped(
        &self,
        surface: u64,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
        spare: Option<(wgpu::Texture, wgpu::TextureView)>,
        after_admission: impl FnOnce(),
        before_renderer: impl FnOnce(),
    ) -> ScopedRasterResult {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let _operation = match self.loss.begin_operation() {
            Ok(operation) => operation,
            Err(loss) => {
                return ScopedRasterResult {
                    result: Err(RasterizeFailure::DeviceLost(loss)),
                    #[cfg(test)]
                    captured_scope_error: None,
                    #[cfg(test)]
                    scope_pending: false,
                };
            },
        };
        let out_of_memory = self
            .device()
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = self.device().push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = self
            .device()
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let rendered = (|| {
            let (texture, view) = self.frame_target(spare, w, h, &clear);
            after_admission();
            if let Some(loss) = self.device_failure() {
                return Err(RasterizeFailure::DeviceLost(loss));
            }
            before_renderer();
            self.renderer
                .render_vello_scaled_for_checked(surface, scene, &view, clear, scale)
                .map_err(|error| RasterizeFailure::ProviderError(Arc::new(error)))?;
            self.qualify_native_raster()?;
            Ok((texture, view))
        })();
        let mut scoped_error = None;
        let mut scope_pending = false;
        for scope in [validation, internal, out_of_memory] {
            use std::future::Future as _;
            let mut future = Box::pin(scope.pop());
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            match future.as_mut().poll(&mut context) {
                std::task::Poll::Ready(Some(error)) => {
                    if scoped_error.is_none() {
                        scoped_error =
                            Some(Arc::new(netrender::VelloError::WgpuErrorFromScope(error)));
                    }
                },
                std::task::Poll::Ready(None) => {},
                std::task::Poll::Pending => scope_pending = true,
            }
        }
        let result = if let Some(loss) = self.device_failure() {
            Err(RasterizeFailure::DeviceLost(loss))
        } else if let Some(error) = &scoped_error {
            Err(RasterizeFailure::ProviderError(error.clone()))
        } else if scope_pending {
            Err(RasterizeFailure::ProviderError(Arc::new(
                netrender::VelloError::WgpuErrorFromScope(wgpu::Error::Internal {
                    source: Box::new(std::io::Error::other(
                        "native GPU error scope did not resolve synchronously",
                    )),
                    description: "native GPU error scope outcome is unavailable".into(),
                }),
            )))
        } else {
            rendered
        };
        if result.is_ok() {
            self.log_raster_spans(w, h);
        }
        ScopedRasterResult {
            result,
            #[cfg(test)]
            captured_scope_error: scoped_error,
            #[cfg(test)]
            scope_pending,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_raster_unavailable(description: impl Into<String>) -> RasterizeFailure {
        let description = description.into();
        RasterizeFailure::ProviderError(Arc::new(netrender::VelloError::WgpuErrorFromScope(
            wgpu::Error::Internal {
                source: Box::new(std::io::Error::other(description.clone())),
                description,
            },
        )))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn qualify_native_raster(&self) -> Result<(), RasterizeFailure> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let timeout = self.take_blocking_raster_timeout();
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if let Some(loss) = self.device_failure() {
                return Err(RasterizeFailure::DeviceLost(loss));
            }
            match self.renderer.poll_vello_curve_quality() {
                Ok(Some((0, 0))) => return Ok(()),
                Ok(Some(_)) => {},
                Ok(None) => {
                    return Err(Self::native_raster_unavailable(
                        "native Classic quality observer is unavailable",
                    ));
                },
                Err(error) => return Err(RasterizeFailure::ProviderError(Arc::new(error))),
            }
            let remaining = deadline
                .checked_duration_since(std::time::Instant::now())
                .filter(|remaining| !remaining.is_zero())
                .ok_or_else(|| {
                    Self::native_raster_unavailable(format!(
                        "native Classic quality completion exceeded {timeout:?}"
                    ))
                })?;
            if let Err(error) = self.device().poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(remaining.min(native_frame::PATIENCE)),
            }) {
                if let Some(loss) = self.device_failure() {
                    return Err(RasterizeFailure::DeviceLost(loss));
                }
                // Recheck quality and loss between waits on the same submission.
                if matches!(error, wgpu::PollError::Timeout) && remaining > native_frame::PATIENCE {
                    continue;
                }
                return Err(Self::native_raster_unavailable(format!(
                    "native Classic quality completion failed: {error}"
                )));
            }
            std::thread::yield_now();
        }
    }

    pub fn rasterize_scaled(
        &self,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        scale: f32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        #[cfg(target_arch = "wasm32")]
        let _renderer_access = self.try_renderer().expect("checked renderer access refused");
        let (tex, view) = self.scene_target(w, h);
        self.renderer
            .render_vello_scaled(scene, &view, clear, scale);
        self.log_raster_spans(w, h);
        (tex, view)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn rasterize_scaled_into(
        &self,
        scene: &Scene,
        target: &wgpu::TextureView,
        clear: ColorLoad,
        scale: f32,
    ) -> Result<(), RasterizeFailure> {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let _operation = self.loss.begin_operation().map_err(RasterizeFailure::DeviceLost)?;
        let result = self.renderer.render_vello_scaled_checked(scene, target, clear, scale);
        if let Some(loss) = self.device_failure() {
            return Err(RasterizeFailure::DeviceLost(loss));
        }
        result.map_err(|error| RasterizeFailure::ProviderError(Arc::new(error)))?;
        let texture = target.texture();
        self.log_raster_spans(texture.width(), texture.height());
        Ok(())
    }

    pub fn rasterize_scaled_with_external_textures(
        &self,
        scene: &Scene,
        w: u32,
        h: u32,
        clear: ColorLoad,
        _scale: f32,
        external_textures: &[netrender::ExternalTextureComposite<'_>],
    ) -> (wgpu::Texture, wgpu::TextureView) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        #[cfg(target_arch = "wasm32")]
        let _renderer_access = self.try_renderer().expect("checked renderer access refused");
        let mut compositor = CaptureMasterCompositor::default();
        let base_color = match clear {
            ColorLoad::Clear(color) => netrender::peniko::Color::new([
                color.r as f32,
                color.g as f32,
                color.b as f32,
                color.a as f32,
            ]),
            ColorLoad::Load => netrender::peniko::Color::new([0.0, 0.0, 0.0, 0.0]),
        };
        self.renderer.render_with_compositor_and_external_textures(
            scene,
            wgpu::TextureFormat::Rgba8Unorm,
            &mut compositor,
            base_color,
            external_textures,
        );
        let master = compositor
            .master
            .expect("NetRender ordered rasterization must present a master texture");
        let source = master.create_view(&wgpu::TextureViewDescriptor::default());
        let (texture, view) = self.scene_target(w, h);
        self.renderer.compose_external_texture(
            &source,
            &view,
            wgpu::TextureFormat::Rgba8Unorm,
            w,
            h,
            netrender::ExternalTexturePlacement::new([0.0, 0.0, w as f32, h as f32]),
        );
        self.log_raster_spans(w, h);
        (texture, view)
    }

    fn frame_target(
        &self,
        spare: Option<(wgpu::Texture, wgpu::TextureView)>,
        w: u32,
        h: u32,
        clear: &ColorLoad,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let fits = |texture: &wgpu::Texture| {
            (texture.width(), texture.height()) == (w, h)
                && texture.format() == wgpu::TextureFormat::Rgba8Unorm
                && matches!(clear, ColorLoad::Clear(_))
        };
        spare
            .filter(|(texture, _)| fits(texture))
            .unwrap_or_else(|| self.scene_target(w, h))
    }

    pub fn scene_target(&self, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        let device = self.device();
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("genet-render-host scene"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            label: Some("genet-render-host scene view"),
            format: Some(wgpu::TextureFormat::Rgba8Unorm),
            ..Default::default()
        });
        (tex, view)
    }

    fn log_raster_spans(&self, w: u32, h: u32) {
        #[cfg(not(feature = "classic-vello"))]
        self.unavailable();
        if tracing::enabled!(target: "genet_render_host::raster", tracing::Level::DEBUG) {
            if let Some(t) = self.renderer.last_frame_timings() {
                let us = |n: &str| t.span(n).map(|d| d.as_micros() as u64).unwrap_or(0);
                tracing::debug!(
                    target: "genet_render_host::raster",
                    w,
                    h,
                    total_us = t.total.as_micros() as u64,
                    tile_invalidate_us = us("tile_invalidate"),
                    dirty_tile_rebuild_us = us("dirty_tile_rebuild"),
                    master_compose_us = us("master_compose"),
                    vello_render_us = us("vello_render"),
                    dirty_tiles = self.renderer.vello_last_dirty_count().unwrap_or(0),
                    "raster spans"
                );
            }
        }
    }
}

pub struct WindowSurface {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
    readback_diagnostics:Option<u32>,
    #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
    readback_configuration_pending:std::cell::Cell<bool>,
}

impl WindowSurface {
    #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
    pub fn prepare_readback_diagnostics(
        &self, core:&RenderCore, commands:&BrowserFrameCommands<'_>,
    ) -> Result<SurfaceCapturePreparation,SurfaceReadbackFailure> {
        if !commands.matches_core(core) { return Err(SurfaceReadbackFailure::WrongFrame); }
        if let Some(loss)=core.device_failure() { return Err(SurfaceReadbackFailure::DeviceLost(loss)); }
        if core.device().as_webgpu().is_none() { return Err(SurfaceReadbackFailure::Unsupported("actual WebGPU only")); }
        let advertised=self.readback_diagnostics.ok_or(SurfaceReadbackFailure::Unsupported("ordinary surface did not opt in"))?;
        let configuration=SurfaceCaptureConfiguration::from_window(advertised,&self.surface_config)?;
        let did_configure=self.readback_configuration_pending.replace(false);
        if did_configure { self.surface.configure(commands.device(),&self.surface_config); }
        if let Some(loss)=core.device_failure() { return Err(SurfaceReadbackFailure::DeviceLost(loss)); }
        Ok(SurfaceCapturePreparation::new(configuration,did_configure))
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.surface_config.format
    }

    pub fn resize(&mut self, core: &RenderCore, width: u32, height: u32) {
        if core.device_failure().is_some() {
            return;
        }
        self.surface_config.width = width.max(1);
        self.surface_config.height = height.max(1);
        #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
        if self.readback_diagnostics.is_some() {
            self.readback_configuration_pending.set(true);
            return;
        }
        self.surface.configure(core.device(), &self.surface_config);
    }

    pub fn acquire(&self, core: &RenderCore) -> Option<wgpu::SurfaceTexture> {
        match self.acquire_status(core) {
            SurfaceAcquire::Frame(frame) => Some(frame),
            _ => None,
        }
    }
    pub fn acquire_status(&self, core: &RenderCore) -> SurfaceAcquire {
        if let Some(loss) = core.device_failure() {
            return SurfaceAcquire::DeviceLost(loss);
        }
        #[cfg(all(target_arch = "wasm32", feature = "browser-surface-readback-diagnostics"))]
        if self.readback_configuration_pending.get() {
            return SurfaceAcquire::Unavailable { reason:"diagnostic surface awaits scoped configuration".into() };
        }
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => SurfaceAcquire::Frame(frame),
            wgpu::CurrentSurfaceTexture::Outdated => {
                if let Some(loss) = core.device_failure() {
                    return SurfaceAcquire::DeviceLost(loss);
                }
                self.surface.configure(core.device(), &self.surface_config);
                SurfaceAcquire::Reconfigured
            },
            wgpu::CurrentSurfaceTexture::Lost => {
                if let Some(loss) = core.device_failure() {
                    return SurfaceAcquire::DeviceLost(loss);
                }
                SurfaceAcquire::SurfaceLost
            },
            other => {
                if let Some(loss) = core.device_failure() {
                    return SurfaceAcquire::DeviceLost(loss);
                }
                SurfaceAcquire::Unavailable {
                    reason: format!("surface acquire skipped: {other:?}"),
                }
            },
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod admitted_raster_tests {
    use super::*;
    #[test]
    #[ignore = "actual device destruction; coordinator executes serialized GPU gate"]
    fn actual_device_destroy_after_raster_admission_is_typed_and_does_not_panic() {
        let core = RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(8),
            enable_vello: true,
            ..Default::default()
        })
        .expect("an actual adapter is required for this ignored gate");
        let scene = Scene::new(32, 24);
        let result = core.rasterize_scaled_for_admitted(
            0x6164_6d69_7373,
            &scene,
            32,
            24,
            ColorLoad::Clear(wgpu::Color::TRANSPARENT),
            1.0,
            None,
            || {
                core.device().destroy();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while core.device_failure().is_none() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "actual loss callback did not arrive within five seconds"
                    );
                    let _ = core.device().poll(wgpu::PollType::Poll);
                    std::thread::yield_now();
                }
                assert!(
                    core.loss_notice().is_none(),
                    "the admitted raster still prevents replacement readiness"
                );
            },
        );
        match result {
            Err(RasterizeFailure::DeviceLost(loss)) => {
                assert_eq!(loss, core.loss_notice().expect("admission has now drained"));
                assert_eq!(loss.reason, wgpu::DeviceLostReason::Destroyed);
            },
            _ => panic!("mid-admission destruction must refuse the frame without unwinding"),
        }
        assert!(matches!(
            core.try_rasterize_scaled_for(
                0x6164_6d69_7373,
                &scene,
                32,
                24,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            ),
            Err(RasterizeFailure::DeviceLost(_))
        ));
    }
    #[test]
    #[ignore = "actual healthy-device curve refusal; coordinator executes serialized GPU gate"]
    fn finite_huge_curve_returns_provider_error_and_valid_raster_recovers_on_same_core() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Instant;
        let core = Arc::new(
            RenderCore::boot(NetrenderOptions {
                tile_cache_size: Some(8),
                enable_vello: true,
                ..Default::default()
            })
            .expect("an actual adapter is required for this ignored gate"),
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let owner = SharedRenderCore::with_factory(
            core.clone(),
            Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                Err("healthy provider refusal must never request replacement".into())
            }),
        );
        let generation = core.generation();
        let deadline = Instant::now() + Duration::from_secs(5);
        fn pixels(core: &RenderCore, texture: &wgpu::Texture, deadline: Instant) -> RgbaFrame {
            let mut pending = core.start_rgba8_readback(texture, 32, 24).unwrap();
            loop {
                assert!(
                    Instant::now() < deadline,
                    "healthy-refusal gate exceeded five seconds"
                );
                if let Some(frame) = pending.poll() {
                    return frame.unwrap();
                }
                std::thread::yield_now();
            }
        }
        let mut valid = Scene::new(32, 24);
        valid.push_rect(0.0, 0.0, 32.0, 24.0, [0.25, 0.5, 0.75, 1.0]);
        let (baseline_texture, _) = core
            .try_rasterize_scaled_for(
                0x6865_616c_7468,
                &valid,
                32,
                24,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            )
            .unwrap();
        let baseline = pixels(&core, &baseline_texture, deadline);
        assert!(!baseline.is_blank());
        while core.renderer().poll_vello_curve_quality().unwrap() != Some((0, 0)) {
            assert!(
                Instant::now() < deadline,
                "baseline quality observation exceeded five seconds"
            );
            std::thread::yield_now();
        }
        let mut huge = Scene::new(32, 24);
        let mut path = netrender::scene::ScenePath::new();
        path.move_to(0.0, 0.0)
            .cubic_to(0.0, 1e30, 1e30, 1e30, 31.0, 0.0)
            .line_to(0.0, 0.0)
            .close();
        huge.push_shape_filled(path, [1.0, 0.0, 0.0, 1.0]);
        match core.try_rasterize_scaled_for(
            0x6865_616c_7468,
            &huge,
            32,
            24,
            ColorLoad::Clear(wgpu::Color::TRANSPARENT),
            1.0,
        ) {
            Err(RasterizeFailure::ProviderError(error)) => {
                assert!(
                    matches!(&*error, netrender::VelloError::CurveEstimateLimit { lines, limit }
                    if *lines as usize > *limit)
                );
            },
            _ => panic!("the real finite curve estimate must return its typed provider refusal"),
        }
        assert_eq!(
            core.renderer().vello_curve_quality_status(),
            Some((0, 0)),
            "estimate refusal must not submit a huge frame or allocate its quality counters"
        );
        assert!(core.device_failure().is_none());
        assert_eq!(core.generation(), generation);
        assert!(Arc::ptr_eq(&owner.current().unwrap(), &core));
        assert!(
            matches!(owner.status(), RecoveryStatus::Ready { generation: actual } if actual == generation)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (after_texture, _) = core
            .try_rasterize_scaled_for(
                0x6865_616c_7468,
                &valid,
                32,
                24,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            )
            .unwrap();
        assert_eq!(pixels(&core, &after_texture, deadline).rgba, baseline.rgba);

        let (shared_texture, shared_view) = core.scene_target(32, 24);
        let shared_error = core
            .renderer()
            .render_vello_scaled_checked(
                &huge,
                &shared_view,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            )
            .unwrap_err();
        assert!(matches!(
            shared_error,
            netrender::VelloError::CurveEstimateLimit { .. }
        ));
        assert!(
            core.renderer().vello_cached_tile_count().unwrap() > 0,
            "the shared tile-scene store must be restored even on provider refusal"
        );
        core.renderer()
            .render_vello_scaled_checked(
                &valid,
                &shared_view,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            )
            .unwrap();
        assert_eq!(pixels(&core, &shared_texture, deadline).rgba, baseline.rgba);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(core.device_failure().is_none());
    }
    #[test]
    #[ignore = "actual destruction after final native precheck; coordinator executes serialized GPU gate"]
    fn native_scope_captures_actual_renderer_errors_after_final_precheck_loss() {
        let core = RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(8),
            enable_vello: true,
            ..Default::default()
        })
        .expect("an actual adapter is required for this ignored gate");
        let mut scene = Scene::new(32, 24);
        scene.push_rect(0.0, 0.0, 32.0, 24.0, [0.25, 0.5, 0.75, 1.0]);
        let outcome = core.rasterize_scaled_for_scoped(
            0x7363_6f70_6564,
            &scene,
            32,
            24,
            ColorLoad::Clear(wgpu::Color::TRANSPARENT),
            1.0,
            None,
            || {},
            || {
                core.device().destroy();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while core.device_failure().is_none() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "actual loss callback did not arrive within five seconds"
                    );
                    let _ = core.device().poll(wgpu::PollType::Poll);
                    std::thread::yield_now();
                }
                assert!(
                    core.loss_notice().is_none(),
                    "raster admission still owns the generation"
                );
            },
        );
        assert!(
            !outcome.scope_pending,
            "native scope results must be observed synchronously"
        );
        assert!(
            matches!(
                outcome.captured_scope_error.as_deref(),
                Some(netrender::VelloError::WgpuErrorFromScope(_))
            ),
            "the actual invalid renderer buffer calls must be captured by native wgpu scopes"
        );
        match outcome.result {
            Err(RasterizeFailure::DeviceLost(loss)) => {
                assert_eq!(
                    loss,
                    core.loss_notice()
                        .expect("scoped submission admission has drained")
                );
                assert_eq!(loss.reason, wgpu::DeviceLostReason::Destroyed);
            },
            _ => panic!("native scoped loss must return a typed refusal, never an output"),
        }
        assert!(matches!(
            core.try_rasterize_scaled_for(
                0x7363_6f70_6564,
                &scene,
                32,
                24,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            ),
            Err(RasterizeFailure::DeviceLost(_))
        ));
    }
    #[test]
    #[ignore = "actual current-frame shader refusal; coordinator executes serialized GPU gate"]
    fn round_cap_shader_quality_refuses_current_frame_before_checked_raster_success() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let core = Arc::new(
            RenderCore::boot(NetrenderOptions {
                tile_cache_size: Some(32),
                enable_vello: true,
                ..Default::default()
            })
            .expect("an actual adapter is required for this ignored gate"),
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let owner = SharedRenderCore::with_factory(
            core.clone(),
            Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                Err("shader quality refusal must not replace a healthy device".into())
            }),
        );
        let generation = core.generation();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut path = netrender::scene::ScenePath::new();
        path.move_to(8.0, 12.0).line_to(24.0, 12.0);
        let mut scene = Scene::new(32, 24);
        scene.push_shape_stroked(path, [0.25, 0.5, 0.75, 1.0], 40_000_000.0);
        let netrender::scene::SceneOp::Shape(shape) = &mut scene.ops[0] else {
            unreachable!()
        };
        shape.stroke.as_mut().unwrap().cap = netrender::scene::SceneStrokeCap::Round;
        match core.try_rasterize_scaled_for(
            0x726f_756e_6463,
            &scene,
            32,
            24,
            ColorLoad::Clear(wgpu::Color::TRANSPARENT),
            1.0,
        ) {
            Err(RasterizeFailure::ProviderError(error)) => {
                assert!(
                    matches!(&*error, netrender::VelloError::CurveFlatteningLimit),
                    "the current submitted frame's actual shader refusal must be observed: {error:?}"
                );
            },
            _ => panic!(
                "the current frame must be refused before the checked API can return a texture"
            ),
        }
        assert!(
            std::time::Instant::now() < deadline,
            "shader-quality gate exceeded five seconds"
        );
        assert_eq!(
            core.renderer().vello_curve_quality_status(),
            Some((0, 0)),
            "the single rejected frame's counter buffer must be retired"
        );
        assert!(core.device_failure().is_none());
        assert_eq!(core.generation(), generation);
        assert!(Arc::ptr_eq(&owner.current().unwrap(), &core));
        assert!(
            matches!(owner.status(), RecoveryStatus::Ready { generation: actual } if actual == generation)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut valid = Scene::new(32, 24);
        valid.push_rect(0.0, 0.0, 32.0, 24.0, [0.25, 0.5, 0.75, 1.0]);
        let (texture, _) = core
            .try_rasterize_scaled_for(
                0x726f_756e_6463,
                &valid,
                32,
                24,
                ColorLoad::Clear(wgpu::Color::TRANSPARENT),
                1.0,
            )
            .unwrap();
        assert_eq!(
            core.renderer().vello_curve_quality_status(),
            Some((0, 0)),
            "a successful native checked raster must already have qualified its own counters"
        );
        let mut pixels = core.start_rgba8_readback(&texture, 32, 24).unwrap();
        loop {
            assert!(
                std::time::Instant::now() < deadline,
                "shader-quality/readback gate exceeded five seconds"
            );
            if let Some(frame) = pixels.poll() {
                assert!(!frame.unwrap().is_blank());
                break;
            }
            std::thread::yield_now();
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
