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

struct DxgiSurface {
    visual: IDCompositionVisual,
    transform: IDCompositionMatrixTransform,
    clip: IDCompositionRectangleClip,
    opacity_effect: IDCompositionEffectGroup,
    swapchain: IDXGISwapChain3,
    destination: Texture,
    size: (u32, u32),
}

const INITIAL_SIZE: u32 = 256;

pub struct WindowsDxgiBackend {
    dcomp_device: IDCompositionDevice,
    _target: IDCompositionTarget,
    root_visual: IDCompositionVisual,
    swapchain: IDXGISwapChain3,
    dxgi_factory: IDXGIFactory4,
    swapchain_size: (u32, u32),
    queue: ID3D12CommandQueue,
    host: HostWgpuContext,
    surfaces: FxHashMap<SurfaceKey, DxgiSurface>,
    dx12_sync: Dx12FenceSynchronizer,
}

unsafe impl Send for WindowsDxgiBackend {}

impl WindowsDxgiBackend {
    pub fn new(host: &HostWgpuContext, hwnd: HWND) -> Result<Self, BackendError> {
        if host.backend != InteropBackend::Dx12 {
            return Err(BackendError::WrongBackend(host.backend));
        }

        let dx12_sync = Dx12FenceSynchronizer::new(host)
            .map_err(|e| BackendError::FenceInit(format!("{e}")))?;

        let d3d_queue: ID3D12CommandQueue = unsafe {
            let hal_queue = host
                .queue
                .as_hal::<wgpu::wgc::api::Dx12>()
                .ok_or(BackendError::NoHalDevice)?;
            let q = hal_queue.as_raw().clone();
            drop(hal_queue);
            q
        };

        let dcomp_device: IDCompositionDevice = unsafe {
            let no_dxgi: Option<&IDXGIDevice> = None;
            DCompositionCreateDevice::<_, IDCompositionDevice>(no_dxgi)
                .map_err(|e| BackendError::DComp(format!("CreateDevice: {e}")))?
        };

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

        let dxgi_factory: IDXGIFactory4 = unsafe {
            CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_DEBUG)
                .or_else(|_| {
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

    fn retire_swapchains(&self, chains: Vec<IDXGISwapChain3>) {
        self.host.queue.submit([]);
        self.host.queue.on_submitted_work_done(move || drop(chains));
    }

    pub fn present_master(&mut self, master: &Texture) -> Result<(), BackendError> {
        let size = master.size();
        if (size.width, size.height) != self.swapchain_size {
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

#[derive(Debug)]
pub enum BackendError {
    WrongBackend(InteropBackend),
    NoHalDevice,
    FenceInit(String),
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
