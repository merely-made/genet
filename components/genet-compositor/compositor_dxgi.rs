/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Windows DXGI Composition `OsCompositorBackend` impl.
//!
//! Bridges netrender's wgpu master texture into a DirectComposition
//! visual tree attached to an HWND. The master and each declared surface
//! use a two-buffer flip-model swapchain on the host's D3D12 queue.
//!
//! ## Construction
//!
//! Call [`WindowsDxgiBackend::new`] with an HWND (the embedder's
//! window) and the [`HostWgpuContext`]. The backend creates a
//! `DCompositionDevice` and swapchains backed by netrender's D3D12 queue,
//! a `Target` bound to the HWND, and a root visual that holds the
//! per-`SurfaceKey` children.
//!
//! After rendering, a wgpu copy writes DXGI's current backbuffer and restores
//! its PRESENT state. A shared D3D12 fence signals completion of that copy.
//! DirectComposition commits the root or child visual after its native Present.

use rustc_hash::FxHashMap;
use wgpu::Texture;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Resource},
    Graphics::DirectComposition::{
        DCompositionCreateDevice, IDCompositionDevice, IDCompositionEffectGroup,
        IDCompositionMatrixTransform, IDCompositionRectangleClip, IDCompositionTarget,
        IDCompositionVisual,
    },
    Graphics::Dxgi::{
        Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
        CreateDXGIFactory2, DXGI_CREATE_FACTORY_DEBUG, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT,
        DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
        DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory4,
        IDXGISwapChain3,
    },
};
use windows::core::Interface;

use crate::compositor::OsCompositorBackend;
use crate::interop::{Dx12FenceSynchronizer, HostWgpuContext, InteropBackend, SyncMechanism};
use netrender_device::compositor::SurfaceKey;

/// Per-`SurfaceKey` DCOMP node. Holds the child visual, its
/// composition swapchain, and the destination texture the master
/// blits into.
struct DxgiSurface {
    visual: IDCompositionVisual,
    transform: IDCompositionMatrixTransform,
    clip: IDCompositionRectangleClip,
    opacity_effect: IDCompositionEffectGroup,
    swapchain: IDXGISwapChain3,
    /// Destination wgpu texture in D3D12-shared form. Sized to the
    /// surface's `world_bounds` at declare time; reallocated on
    /// resize.
    destination: Texture,
    size: (u32, u32),
}

/// Default initial swapchain size. Resized on the first
/// `present_master` call when the master texture's size is known.
const INITIAL_SIZE: u32 = 256;

/// Windows DXGI Composition backend. One per top-level window.
///
/// Construction allocates:
/// - A `DCompositionDevice` (OS-default; takes our wgpu D3D12 path
///   via the composition swapchain — DCOMP itself doesn't need a
///   handle to our D3D12 device)
/// - A `Target` bound to the embedder's HWND
/// - A root `Visual` that owns per-surface child visuals
/// - An `IDXGISwapChain3` in composition mode, attached to the
///   root visual via [`IDCompositionVisual::SetContent`]. The host queue
///   orders netrender's rendering and the copy into the current backbuffer.
/// - A [`Dx12FenceSynchronizer`] for the producer/consumer fence
///   signal after every submitted copy.
pub struct WindowsDxgiBackend {
    dcomp_device: IDCompositionDevice,
    _target: IDCompositionTarget,
    root_visual: IDCompositionVisual,
    /// Composition swapchain. Backbuffer is the destination of the
    /// per-frame master copy.
    swapchain: IDXGISwapChain3,
    /// DXGI factory reused for per-surface composition swapchains.
    dxgi_factory: IDXGIFactory4,
    /// Current swapchain backbuffer dimensions. Reallocated on
    /// `ResizeBuffers` when the master changes shape.
    swapchain_size: (u32, u32),
    /// The wgpu D3D12 command queue. Cached at construction so the
    /// per-frame copy + present path doesn't re-pull it each call.
    /// This is the same queue netrender's submits run on, so the
    /// submit-then-copy ordering on this queue is naturally
    /// FIFO-correct without an explicit fence wait.
    queue: ID3D12CommandQueue,
    host: HostWgpuContext,
    surfaces: FxHashMap<SurfaceKey, DxgiSurface>,
    dx12_sync: Dx12FenceSynchronizer,
}

unsafe impl Send for WindowsDxgiBackend {}

impl WindowsDxgiBackend {
    /// Create a backend bound to `hwnd` over `host`'s wgpu D3D12
    /// device.
    ///
    /// Returns `Err` if `host.backend != InteropBackend::Dx12`, if the
    /// `IDXGIDevice` can't be obtained from the wgpu device, or if any
    /// DCOMP API call fails.
    pub fn new(host: &HostWgpuContext, hwnd: HWND) -> Result<Self, BackendError> {
        if host.backend != InteropBackend::Dx12 {
            return Err(BackendError::WrongBackend(host.backend));
        }

        let dx12_sync = Dx12FenceSynchronizer::new(host)
            .map_err(|e| BackendError::FenceInit(format!("{e}")))?;

        // Pull the wgpu D3D12 command queue out — the composition
        // swapchain needs it as its "device queue" so netrender's
        // submits land directly into the swapchain backbuffer.
        let d3d_queue: ID3D12CommandQueue = unsafe {
            let hal_queue = host
                .queue
                .as_hal::<wgpu::wgc::api::Dx12>()
                .ok_or(BackendError::NoHalDevice)?;
            let q = hal_queue.as_raw().clone();
            drop(hal_queue);
            q
        };

        // DCOMP device — `DCompositionCreateDevice(None)` tells DCOMP
        // to use the OS's default Direct3D device. That's the right
        // path for our setup: our composition swapchain owns the
        // wgpu D3D12 queue, and DCOMP's role is just to hand the
        // swapchain to the OS compositor via the visual tree.
        let dcomp_device: IDCompositionDevice = unsafe {
            let no_dxgi: Option<&IDXGIDevice> = None;
            DCompositionCreateDevice::<_, IDCompositionDevice>(no_dxgi)
                .map_err(|e| BackendError::DComp(format!("CreateDevice: {e}")))?
        };

        // DCOMP target attached to the HWND. `topmost = true` puts
        // the visual tree above the window's regular paint surface.
        let target: IDCompositionTarget = unsafe {
            dcomp_device
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| BackendError::DComp(format!("CreateTargetForHwnd: {e}")))?
        };

        let root_visual: IDCompositionVisual = unsafe {
            dcomp_device
                .CreateVisual()
                .map_err(|e| BackendError::DComp(format!("CreateVisual(root): {e}")))?
        };

        // DXGI factory + composition swapchain.
        let dxgi_factory: IDXGIFactory4 = unsafe {
            CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_DEBUG)
                .or_else(|_| {
                    // Fall back to a non-debug factory if the debug
                    // layer isn't available (typical on shipping
                    // installs without the Windows SDK debug bits).
                    CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
                })
                .map_err(|e| BackendError::DComp(format!("CreateDXGIFactory2: {e}")))?
        };

        let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: INITIAL_SIZE,
            Height: INITIAL_SIZE,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Stereo: false.into(),
            Flags: 0,
        };
        let swapchain: IDXGISwapChain3 = unsafe {
            dxgi_factory
                .CreateSwapChainForComposition(&d3d_queue, &swap_desc, None)
                .and_then(|chain| chain.cast())
                .map_err(|e| BackendError::DComp(format!("CreateSwapChainForComposition: {e}")))?
        };

        unsafe {
            root_visual
                .SetContent(&swapchain)
                .map_err(|e| BackendError::DComp(format!("Visual::SetContent: {e}")))?;
            target
                .SetRoot(&root_visual)
                .map_err(|e| BackendError::DComp(format!("SetRoot: {e}")))?;
            dcomp_device
                .Commit()
                .map_err(|e| BackendError::DComp(format!("Commit(initial): {e}")))?;
        }

        Ok(Self {
            dcomp_device,
            _target: target,
            root_visual,
            swapchain,
            dxgi_factory,
            swapchain_size: (INITIAL_SIZE, INITIAL_SIZE),
            queue: d3d_queue,
            host: host.clone(),
            surfaces: FxHashMap::default(),
            dx12_sync,
        })
    }

    /// Shared fence for consumers waiting on a copy submitted by this backend.
    pub fn dx12_sync(&self) -> &Dx12FenceSynchronizer {
        &self.dx12_sync
    }

    fn create_composition_swapchain(
        &self,
        width: u32,
        height: u32,
        label: &str,
    ) -> Result<IDXGISwapChain3, BackendError> {
        let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Stereo: false.into(),
            Flags: 0,
        };
        unsafe {
            self.dxgi_factory
                .CreateSwapChainForComposition(&self.queue, &swap_desc, None)
                .and_then(|chain| chain.cast())
                .map_err(|e| {
                    BackendError::DComp(format!(
                        "CreateSwapChainForComposition({label}, {width}x{height}): {e}"
                    ))
                })
        }
    }

    fn configure_surface_visual(
        surface: &DxgiSurface,
        clip: Option<[f32; 4]>,
    ) -> Result<(), BackendError> {
        let [left, top, right, bottom] =
            clip.unwrap_or([0.0, 0.0, surface.size.0 as f32, surface.size.1 as f32]);
        unsafe {
            surface
                .clip
                .SetLeft2(left)
                .map_err(|e| BackendError::DComp(format!("RectangleClip::SetLeft2: {e}")))?;
            surface
                .clip
                .SetTop2(top)
                .map_err(|e| BackendError::DComp(format!("RectangleClip::SetTop2: {e}")))?;
            surface
                .clip
                .SetRight2(right)
                .map_err(|e| BackendError::DComp(format!("RectangleClip::SetRight2: {e}")))?;
            surface
                .clip
                .SetBottom2(bottom)
                .map_err(|e| BackendError::DComp(format!("RectangleClip::SetBottom2: {e}")))?;
        }
        Ok(())
    }

    fn apply_surface_state(
        surface: &DxgiSurface,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), BackendError> {
        let [m11, m12, m21, m22, dx, dy] = transform;
        unsafe {
            surface
                .transform
                .SetMatrixElement2(0, 0, m11)
                .map_err(|e| BackendError::DComp(format!("MatrixTransform::Set(0,0): {e}")))?;
            surface
                .transform
                .SetMatrixElement2(0, 1, m12)
                .map_err(|e| BackendError::DComp(format!("MatrixTransform::Set(0,1): {e}")))?;
            surface
                .transform
                .SetMatrixElement2(1, 0, m21)
                .map_err(|e| BackendError::DComp(format!("MatrixTransform::Set(1,0): {e}")))?;
            surface
                .transform
                .SetMatrixElement2(1, 1, m22)
                .map_err(|e| BackendError::DComp(format!("MatrixTransform::Set(1,1): {e}")))?;
            surface
                .transform
                .SetMatrixElement2(2, 0, dx)
                .map_err(|e| BackendError::DComp(format!("MatrixTransform::Set(2,0): {e}")))?;
            surface
                .transform
                .SetMatrixElement2(2, 1, dy)
                .map_err(|e| BackendError::DComp(format!("MatrixTransform::Set(2,1): {e}")))?;
            Self::configure_surface_visual(surface, clip)?;
            surface
                .opacity_effect
                .SetOpacity2(opacity.clamp(0.0, 1.0))
                .map_err(|e| BackendError::DComp(format!("EffectGroup::SetOpacity: {e}")))?;
        }
        Ok(())
    }

    fn present_surface(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), BackendError> {
        let Some(surface) = self.surfaces.get(&key) else {
            return Err(BackendError::DComp(format!(
                "present_surface({key:?}): surface not declared"
            )));
        };

        Self::apply_surface_state(surface, transform, clip, opacity)?;

        Self::copy_to_backbuffer(&self.host, &surface.swapchain, &surface.destination)?;
        self.present_swapchain(&surface.swapchain)
    }

    /// Write the whole current flip buffer using the same device and queue as the
    /// source. wgpu tracks the source state and retires the encoder and resources
    /// when this submission completes, including across surface destruction.
    fn copy_to_backbuffer(
        host: &HostWgpuContext,
        swapchain: &IDXGISwapChain3,
        source: &Texture,
    ) -> Result<(), BackendError> {
        let size = source.size();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        if source.format().remove_srgb_suffix() != format
            || source.dimension() != wgpu::TextureDimension::D2
            || size.depth_or_array_layers != 1
            || source.sample_count() != 1
            || !source.usage().contains(wgpu::TextureUsages::COPY_SRC)
        {
            return Err(BackendError::DComp(format!(
                "incompatible swapchain copy source: {:?}",
                source.format()
            )));
        }
        // SAFETY: our flip chain was created on this host queue with this format,
        // one mip and one sample, at the source dimensions. DXGI owns the buffer
        // in PRESENT state. GetBuffer supplies a strong reference consumed by
        // wgpu. We overwrite the entire buffer before exposing its contents.
        let destination = unsafe {
            let index = swapchain.GetCurrentBackBufferIndex();
            let resource = swapchain
                .GetBuffer::<ID3D12Resource>(index)
                .map_err(|e| BackendError::DComp(format!("GetBuffer({index}): {e}")))?;
            let raw = wgpu::hal::dx12::Device::texture_from_raw(
                resource,
                format,
                wgpu::TextureDimension::D2,
                size,
                1,
                1,
            );
            host.device.create_texture_from_hal::<wgpu::wgc::api::Dx12>(
                raw,
                &wgpu::TextureDescriptor {
                    label: Some("DXGI flip buffer"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::TextureUses::PRESENT,
            )
        };
        let mut encoder = host
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("DXGI present copy"),
            });
        encoder.copy_texture_to_texture(source.as_image_copy(), destination.as_image_copy(), size);
        encoder.transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: &destination,
                selector: None,
                state: wgpu::TextureUses::PRESENT,
            }),
        );
        host.queue.submit([encoder.finish()]);
        destination.destroy();
        Ok(())
    }

    fn present_swapchain(&self, swapchain: &IDXGISwapChain3) -> Result<(), BackendError> {
        self.dx12_sync
            .signal_after_submit()
            .map_err(|e| BackendError::DComp(format!("signal copy completion: {e}")))?;
        unsafe {
            swapchain
                .Present(0, DXGI_PRESENT(0))
                .ok()
                .map_err(|e| BackendError::DComp(format!("Present: {e}")))?;
            self.dcomp_device
                .Commit()
                .map_err(|e| BackendError::DComp(format!("Commit: {e}")))?;
        }
        Ok(())
    }

    // A native Present follows its wgpu copy on the queue. A wgpu callback
    // registered against only that copy may run while DXGI still uses a buffer.
    fn retire_swapchains(&self, chains: Vec<IDXGISwapChain3>) {
        self.host.queue.submit([]);
        self.host.queue.on_submitted_work_done(move || drop(chains));
    }

    /// Copy the master into DXGI's current flip buffer and commit the root visual.
    pub fn present_master(&mut self, master: &Texture) -> Result<(), BackendError> {
        let size = master.size();
        if (size.width, size.height) != self.swapchain_size {
            // DXGI Present also enqueues work after the wgpu copy. Insert the
            // retirement submission after those presents before releasing the
            // old buffers. Waiting for just the previous copy is insufficient.
            let retired = self.host.queue.submit([]);
            self.host
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(retired),
                    timeout: Some(std::time::Duration::from_secs(1)),
                })
                .map_err(|e| BackendError::DComp(format!("retire buffers before resize: {e}")))?;
            unsafe {
                self.swapchain
                    .ResizeBuffers(
                        2,
                        size.width,
                        size.height,
                        DXGI_FORMAT_R8G8B8A8_UNORM,
                        DXGI_SWAP_CHAIN_FLAG(0),
                    )
                    .map_err(|e| BackendError::DComp(format!("ResizeBuffers: {e}")))?;
            }
            self.swapchain_size = (size.width, size.height);
        }
        Self::copy_to_backbuffer(&self.host, &self.swapchain, master)?;
        self.present_swapchain(&self.swapchain)
    }
}

impl Drop for WindowsDxgiBackend {
    fn drop(&mut self) {
        let chains = std::iter::once(self.swapchain.clone())
            .chain(
                self.surfaces
                    .values()
                    .map(|surface| surface.swapchain.clone()),
            )
            .collect();
        self.retire_swapchains(chains);
    }
}

impl OsCompositorBackend for WindowsDxgiBackend {
    fn interop_backend(&self) -> InteropBackend {
        InteropBackend::Dx12
    }

    fn sync_mechanism(&self) -> SyncMechanism {
        SyncMechanism::ExplicitFence
    }

    fn present_master(
        &mut self,
        master: &Texture,
    ) -> Result<(), crate::compositor::BoxedBackendError> {
        WindowsDxgiBackend::present_master(self, master)
            .map_err(|err| Box::new(err) as crate::compositor::BoxedBackendError)
    }

    fn declare(
        &mut self,
        key: SurfaceKey,
        host: &crate::interop::HostWgpuContext,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture, crate::compositor::BoxedBackendError> {
        // Allocate the destination wgpu texture (same shape the
        // trait default uses). Then do the OS-side bookkeeping:
        // create a child `IDCompositionVisual`, attach a composition
        // swapchain as its content, and add it above the master root
        // content so `present` can update transform/clip/opacity and
        // copy the destination into the child swapchain each frame.
        let destination = host.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WindowsDxgiBackend surface destination"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let visual = unsafe { self.dcomp_device.CreateVisual() }
            .map_err(|e| Box::new(BackendError::DComp(format!("CreateVisual: {e}"))))?;
        let transform = unsafe { self.dcomp_device.CreateMatrixTransform() }
            .map_err(|e| Box::new(BackendError::DComp(format!("CreateMatrixTransform: {e}"))))?;
        let clip = unsafe { self.dcomp_device.CreateRectangleClip() }
            .map_err(|e| Box::new(BackendError::DComp(format!("CreateRectangleClip: {e}"))))?;
        let opacity_effect = unsafe { self.dcomp_device.CreateEffectGroup() }
            .map_err(|e| BackendError::DComp(format!("CreateEffectGroup: {e}")))?;
        let swapchain = self
            .create_composition_swapchain(width, height, "surface")
            .map_err(Box::new)?;
        unsafe {
            transform.SetMatrixElement2(0, 0, 1.0).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "MatrixTransform::Set(0,0): {e}"
                )))
            })?;
            transform.SetMatrixElement2(1, 1, 1.0).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "MatrixTransform::Set(1,1): {e}"
                )))
            })?;
            clip.SetLeft2(0.0).map_err(|e| {
                Box::new(BackendError::DComp(format!("RectangleClip::SetLeft2: {e}")))
            })?;
            clip.SetTop2(0.0).map_err(|e| {
                Box::new(BackendError::DComp(format!("RectangleClip::SetTop2: {e}")))
            })?;
            clip.SetRight2(width as f32).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "RectangleClip::SetRight2: {e}"
                )))
            })?;
            clip.SetBottom2(height as f32).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "RectangleClip::SetBottom2: {e}"
                )))
            })?;
            visual.SetContent(&swapchain).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "Visual::SetContent(surface): {e}"
                )))
            })?;
            visual.SetTransform(&transform).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "Visual::SetTransform(surface): {e}"
                )))
            })?;
            visual.SetClip(&clip).map_err(|e| {
                Box::new(BackendError::DComp(format!(
                    "Visual::SetClip(surface): {e}"
                )))
            })?;
            visual
                .SetEffect(&opacity_effect)
                .map_err(|e| BackendError::DComp(format!("Visual::SetEffect: {e}")))?;
            self.root_visual
                .AddVisual(&visual, true, None::<&IDCompositionVisual>)
                .map_err(|e| {
                    Box::new(BackendError::DComp(format!(
                        "RootVisual::AddVisual(surface): {e}"
                    )))
                })?;
            self.dcomp_device.Commit().map_err(|e| {
                Box::new(BackendError::DComp(format!("Commit(declare surface): {e}")))
            })?;
        }
        self.surfaces.insert(
            key,
            DxgiSurface {
                visual,
                transform,
                clip,
                opacity_effect,
                swapchain,
                destination: destination.clone(),
                size: (width, height),
            },
        );
        Ok(destination)
    }

    fn destroy(&mut self, key: SurfaceKey) {
        if let Some(surface) = self.surfaces.remove(&key) {
            unsafe {
                if let Err(err) = self.root_visual.RemoveVisual(&surface.visual) {
                    log::warn!("[WindowsDxgiBackend] RemoveVisual({key:?}) failed: {err}");
                }
                if let Err(err) = self.dcomp_device.Commit() {
                    log::warn!("[WindowsDxgiBackend] Commit(destroy {key:?}) failed: {err}");
                }
            }
            self.retire_swapchains(vec![surface.swapchain]);
        }
    }

    fn present(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), crate::compositor::BoxedBackendError> {
        self.present_surface(key, transform, clip, opacity)
            .map_err(|err| Box::new(err) as crate::compositor::BoxedBackendError)
    }
}

/// Errors raised by [`WindowsDxgiBackend::new`].
#[derive(Debug)]
pub enum BackendError {
    /// The supplied host wgpu context is not running on D3D12.
    WrongBackend(InteropBackend),
    /// Failed to obtain the wgpu-hal D3D12 device.
    NoHalDevice,
    /// The Dx12 fence synchronizer could not be initialised.
    FenceInit(String),
    /// A DirectComposition API call failed.
    DComp(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongBackend(b) => write!(f, "WindowsDxgiBackend requires Dx12, found {b:?}"),
            Self::NoHalDevice => {
                f.write_str("WindowsDxgiBackend: wgpu-hal Dx12 device unavailable")
            },
            Self::FenceInit(m) => write!(f, "WindowsDxgiBackend: fence init failed: {m}"),
            Self::DComp(m) => write!(f, "WindowsDxgiBackend: DComp call failed: {m}"),
        }
    }
}

impl std::error::Error for BackendError {}

#[cfg(test)]
mod tests;
