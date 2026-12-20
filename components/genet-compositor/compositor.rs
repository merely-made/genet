use std::collections::{HashMap, HashSet};

use netrender_device::compositor::{Compositor, PresentedFrame, SurfaceKey};
use rustc_hash::FxHashMap;
use wgpu::Texture;

use crate::interop::{HostWgpuContext, InteropBackend, SyncMechanism};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresentationRoute {
    Display,
    Capture,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresentationStage {
    Master,
    Declare(SurfaceKey),
    Surface(SurfaceKey),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PresentationOutcome {
    DisplayHandoff,
    CaptureReady,
    Pending {
        stage: PresentationStage,
    },
    Failed {
        stage: PresentationStage,
        message: String,
    },
}

pub struct WgpuMasterCaptureBackend {
    surfaces: FxHashMap<SurfaceKey, [f32; 4]>,
    last_master: Option<Texture>,
    last_outcome: Option<PresentationOutcome>,
}

impl WgpuMasterCaptureBackend {
    pub fn new() -> Self {
        Self {
            surfaces: FxHashMap::default(),
            last_master: None,
            last_outcome: None,
        }
    }

    pub fn last_master(&self) -> Option<&Texture> {
        self.last_master.as_ref()
    }
}

impl Default for WgpuMasterCaptureBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Compositor for WgpuMasterCaptureBackend {
    fn declare_surface(&mut self, key: SurfaceKey, world_bounds: [f32; 4]) {
        self.surfaces.insert(key, world_bounds);
    }

    fn destroy_surface(&mut self, key: SurfaceKey) {
        self.surfaces.remove(&key);
    }

    fn present_frame(&mut self, frame: PresentedFrame<'_>) {
        self.last_master = Some(frame.master.clone());
        self.last_outcome = Some(PresentationOutcome::CaptureReady);
    }
}

pub trait PaintCompositor: Compositor + Send {
    fn presentation_route(&self) -> PresentationRoute;

    fn presentation_outcome(&self) -> Option<&PresentationOutcome>;

    fn take_presentation_outcome(&mut self) -> Option<PresentationOutcome>;

    fn last_master(&self) -> Option<&Texture> {
        None
    }
}

impl PaintCompositor for WgpuMasterCaptureBackend {
    fn presentation_route(&self) -> PresentationRoute {
        PresentationRoute::Capture
    }

    fn presentation_outcome(&self) -> Option<&PresentationOutcome> {
        self.last_outcome.as_ref()
    }

    fn take_presentation_outcome(&mut self) -> Option<PresentationOutcome> {
        self.last_outcome.take()
    }

    fn last_master(&self) -> Option<&Texture> {
        WgpuMasterCaptureBackend::last_master(self)
    }
}

impl<B: OsCompositorBackend> PaintCompositor for ServoCompositor<B> {
    fn presentation_route(&self) -> PresentationRoute {
        PresentationRoute::Display
    }

    fn presentation_outcome(&self) -> Option<&PresentationOutcome> {
        self.last_outcome.as_ref()
    }

    fn take_presentation_outcome(&mut self) -> Option<PresentationOutcome> {
        self.last_outcome.take()
    }
}

pub trait OsCompositorBackend: Send {
    fn present_master(&mut self, master: &Texture) -> Result<(), BoxedBackendError>;

    fn interop_backend(&self) -> InteropBackend;

    fn sync_mechanism(&self) -> SyncMechanism {
        SyncMechanism::None
    }

    fn declare(
        &mut self,
        _key: SurfaceKey,
        host: &HostWgpuContext,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture, BoxedBackendError> {
        Ok(host.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("OsCompositorBackend default destination"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        }))
    }

    fn destroy(&mut self, _key: SurfaceKey) {}

    fn present(
        &mut self,
        key: SurfaceKey,
        transform: [f32; 6],
        clip: Option<[f32; 4]>,
        opacity: f32,
    ) -> Result<(), BoxedBackendError>;
}

pub type BoxedBackendError = Box<dyn std::error::Error + Send + Sync + 'static>;

#[derive(Debug)]
pub struct PresentationPending;

impl std::fmt::Display for PresentationPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("presentation buffers in use")
    }
}

impl std::error::Error for PresentationPending {}

pub struct ServoCompositor<B: OsCompositorBackend> {
    host: HostWgpuContext,
    destinations: HashMap<SurfaceKey, Texture>,
    missed_updates: HashSet<SurfaceKey>,
    backend: B,
    last_outcome: Option<PresentationOutcome>,
}

impl<B: OsCompositorBackend> ServoCompositor<B> {
    pub fn new(host: HostWgpuContext, backend: B) -> Self {
        assert_eq!(
            host.backend,
            backend.interop_backend(),
            "ServoCompositor: HostWgpuContext backend ({:?}) does not match OsCompositorBackend ({:?})",
            host.backend,
            backend.interop_backend(),
        );
        Self {
            host,
            destinations: HashMap::new(),
            missed_updates: HashSet::new(),
            backend,
            last_outcome: None,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    fn record_failure(&mut self, stage: PresentationStage, error: BoxedBackendError) {
        if error.is::<PresentationPending>() {
            if matches!(self.last_outcome, Some(PresentationOutcome::DisplayHandoff)) {
                self.last_outcome = Some(PresentationOutcome::Pending { stage });
            }
            return;
        }
        log::warn!("[ServoCompositor] {stage:?} failed: {error}");
        if !matches!(
            self.last_outcome.as_ref(),
            Some(PresentationOutcome::Failed { .. })
        ) {
            self.last_outcome = Some(PresentationOutcome::Failed {
                stage,
                message: error.to_string(),
            });
        }
    }
}

impl<B: OsCompositorBackend> Compositor for ServoCompositor<B> {
    fn declare_surface(&mut self, _key: SurfaceKey, _world_bounds: [f32; 4]) {
    }

    fn destroy_surface(&mut self, key: SurfaceKey) {
        self.missed_updates.remove(&key);
        self.destinations.remove(&key);
        self.backend.destroy(key);
    }

    fn present_frame(&mut self, frame: PresentedFrame<'_>) {
        self.last_outcome = Some(PresentationOutcome::DisplayHandoff);
        if let Err(error) = self.backend.present_master(frame.master) {
            self.missed_updates
                .extend(frame.layers.iter().filter(|l| l.dirty).map(|l| l.key));
            self.record_failure(PresentationStage::Master, error);
            return;
        }

        if frame.layers.is_empty() {
            return;
        }

        let mut encoder =
            frame
                .handles
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("ServoCompositor::present_frame layer blits"),
                });
        let mut recorded_any = false;
        let mut presents = Vec::with_capacity(frame.layers.len());

        for layer in frame.layers {
            let [x0, y0, x1, y1] = layer.source_rect_in_master;
            let w = x1.saturating_sub(x0);
            let h = y1.saturating_sub(y0);
            if w == 0 || h == 0 {
                continue;
            }

            let needs_alloc = match self.destinations.get(&layer.key) {
                Some(t) => {
                    let s = t.size();
                    s.width != w || s.height != h
                },
                None => true,
            };
            if needs_alloc {
                if self.destinations.contains_key(&layer.key) {
                    self.backend.destroy(layer.key);
                    self.destinations.remove(&layer.key);
                }
                match self
                    .backend
                    .declare(layer.key, &self.host, w, h, frame.master.format())
                {
                    Ok(dest) => {
                        self.destinations.insert(layer.key, dest);
                    },
                    Err(err) => {
                        self.record_failure(PresentationStage::Declare(layer.key), err);
                        continue;
                    },
                }
            }

            let dest = match self.destinations.get(&layer.key) {
                Some(d) => d,
                None => continue,
            };

            let missed_update = self.missed_updates.remove(&layer.key);
            if layer.dirty || needs_alloc || missed_update {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: frame.master,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: dest,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                recorded_any = true;
            }

            presents.push((layer.key, layer.world_transform, layer.clip, layer.opacity));
        }

        if recorded_any {
            frame.handles.queue.submit([encoder.finish()]);
        }

        for (key, world_transform, clip, opacity) in presents {
            if let Err(error) = self.backend.present(key, world_transform, clip, opacity) {
                self.record_failure(PresentationStage::Surface(key), error);
            }
        }

        let _ = &self.host;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netrender_device::WgpuHandles;
    use netrender_device::compositor::LayerPresent;

    struct RejectingBackend {
        backend: InteropBackend,
        reject_master: bool,
        busy_master: bool,
        busy_surface: bool,
        reject_declare: bool,
        reject_surface: bool,
        declare_calls: usize,
        surface_calls: usize,
    }

    impl OsCompositorBackend for RejectingBackend {
        fn interop_backend(&self) -> InteropBackend {
            self.backend
        }

        fn present_master(&mut self, _: &Texture) -> Result<(), BoxedBackendError> {
            if self.busy_master {
                return Err(PresentationPending.into());
            }
            if self.reject_master {
                Err("master rejected".into())
            } else {
                Ok(())
            }
        }

        fn declare(
            &mut self,
            _: SurfaceKey,
            host: &HostWgpuContext,
            width: u32,
            height: u32,
            format: wgpu::TextureFormat,
        ) -> Result<Texture, BoxedBackendError> {
            self.declare_calls += 1;
            if self.reject_declare {
                return Err("allocation rejected".into());
            }
            Ok(host.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("H10 mock destination"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }))
        }

        fn present(
            &mut self,
            _: SurfaceKey,
            _: [f32; 6],
            _: Option<[f32; 4]>,
            _: f32,
        ) -> Result<(), BoxedBackendError> {
            self.surface_calls += 1;
            if self.busy_surface {
                return Err(PresentationPending.into());
            }
            if self.reject_surface {
                Err("surface rejected".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn native_errors_and_recovery_are_visible_per_frame() {
        let handles = pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::all(),
                flags: wgpu::InstanceFlags::default(),
                memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
                backend_options: wgpu::BackendOptions::default(),
                display: None,
            });
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    force_fallback_adapter: true,
                    compatible_surface: None,
                    apply_limit_buckets: false,
                })
                .await
                .expect("fallback adapter");
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("H10 outcome test"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults(),
                    ..Default::default()
                })
                .await
                .expect("device");
            WgpuHandles {
                instance,
                adapter,
                device,
                queue,
            }
        });
        let host = HostWgpuContext::new(handles.device.clone(), handles.queue.clone());
        let mut compositor = ServoCompositor::new(
            host.clone(),
            RejectingBackend {
                backend: host.backend,
                reject_master: true,
                busy_master: false,
                busy_surface: false,
                reject_declare: false,
                reject_surface: false,
                declare_calls: 0,
                surface_calls: 0,
            },
        );
        let master = handles.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("H10 mock master"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let empty = PresentedFrame {
            master: &master,
            handles: &handles,
            layers: &[],
        };
        compositor.present_frame(empty);
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::Failed {
                stage: PresentationStage::Master,
                message: "master rejected".into(),
            })
        );
        assert_eq!(compositor.take_presentation_outcome(), None);

        let key = SurfaceKey(7);
        let layer = LayerPresent {
            key,
            source_rect_in_master: [0, 0, 4, 4],
            world_transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            clip: None,
            opacity: 1.0,
            dirty: true,
        };
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&layer),
        });
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::Failed {
                stage: PresentationStage::Master,
                message: "master rejected".into(),
            })
        );
        assert_eq!(compositor.backend.declare_calls, 0);
        assert_eq!(compositor.backend.surface_calls, 0);
        assert!(compositor.destinations.is_empty());

        compositor.backend.reject_master = false;
        compositor.backend.reject_declare = true;
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&layer),
        });
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::Failed {
                stage: PresentationStage::Declare(key),
                message: "allocation rejected".into(),
            })
        );

        compositor.backend.reject_declare = false;
        compositor.backend.reject_surface = true;
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&layer),
        });
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::Failed {
                stage: PresentationStage::Surface(key),
                message: "surface rejected".into(),
            })
        );

        compositor.backend.reject_surface = false;
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&layer),
        });
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::DisplayHandoff)
        );

        compositor.backend.busy_master = true;
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&layer),
        });
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::Pending {
                stage: PresentationStage::Master,
            })
        );
        assert!(compositor.missed_updates.contains(&key));
        compositor.backend.busy_master = false;
        compositor.backend.busy_surface = true;
        let clean = LayerPresent {
            dirty: false,
            ..layer
        };
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&clean),
        });
        assert!(!compositor.missed_updates.contains(&key));
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::Pending {
                stage: PresentationStage::Surface(key),
            })
        );
        compositor.backend.busy_surface = false;
        compositor.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: std::slice::from_ref(&clean),
        });
        assert_eq!(
            compositor.take_presentation_outcome(),
            Some(PresentationOutcome::DisplayHandoff)
        );

        let mut capture = WgpuMasterCaptureBackend::new();
        capture.present_frame(PresentedFrame {
            master: &master,
            handles: &handles,
            layers: &[],
        });
        assert_eq!(capture.presentation_route(), PresentationRoute::Capture);
        assert_eq!(
            capture.take_presentation_outcome(),
            Some(PresentationOutcome::CaptureReady)
        );
    }
}
