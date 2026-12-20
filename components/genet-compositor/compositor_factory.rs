#![allow(unsafe_code)]

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use crate::compositor::{PaintCompositor, PresentationRoute, WgpuMasterCaptureBackend};
use crate::interop::HostWgpuContext;

pub type BoxedFactoryError = Box<dyn std::error::Error + Send + Sync + 'static>;

pub enum CompositorSelection {
    Display(Box<dyn PaintCompositor>),
    CaptureFallback {
        compositor: Box<dyn PaintCompositor>,
        cause: Option<BoxedFactoryError>,
    },
}

impl CompositorSelection {
    pub fn compositor_mut(&mut self) -> &mut dyn PaintCompositor {
        match self {
            Self::Display(compositor) | Self::CaptureFallback { compositor, .. } => {
                compositor.as_mut()
            },
        }
    }

    pub fn into_compositor(self) -> Box<dyn PaintCompositor> {
        match self {
            Self::Display(compositor) | Self::CaptureFallback { compositor, .. } => compositor,
        }
    }
}

pub fn default_compositor_for_window(
    host: HostWgpuContext,
    _display: RawDisplayHandle,
    window: RawWindowHandle,
) -> Result<Box<dyn PaintCompositor>, BoxedFactoryError> {
    #[cfg(target_os = "windows")]
    {
        let RawWindowHandle::Win32(win32) = window else {
            return Err(format!(
                "default_compositor_for_window (windows): expected Win32 \
                 RawWindowHandle, got {window:?}"
            )
            .into());
        };
        let hwnd = windows::Win32::Foundation::HWND(win32.hwnd.get() as *mut _);
        let backend = crate::WindowsDxgiBackend::new(&host, hwnd)
            .map_err(|e| Box::new(e) as BoxedFactoryError)?;
        let compositor = crate::ServoCompositor::new(host, backend);
        Ok(Box::new(compositor))
    }

    #[cfg(target_os = "macos")]
    {
        use objc2::rc::Retained;
        use objc2_app_kit::NSView;
        let RawWindowHandle::AppKit(appkit) = window else {
            return Err(format!(
                "default_compositor_for_window (macos): expected AppKit \
                 RawWindowHandle, got {window:?}"
            )
            .into());
        };
        let ns_view: Retained<NSView> = unsafe {
            Retained::retain(appkit.ns_view.as_ptr() as *mut NSView)
                .ok_or_else(|| -> BoxedFactoryError { "failed to retain NSView".into() })?
        };
        ns_view.setWantsLayer(true);
        let layer = ns_view.layer().ok_or_else(|| -> BoxedFactoryError {
            "NSView.layer returned nil after setWantsLayer; view is not layer-backed".into()
        })?;
        let layer_ptr = Retained::as_ptr(&layer) as *mut std::ffi::c_void;
        let backend = unsafe { crate::MacosCALayerBackend::new(&host, layer_ptr) }
            .map_err(|e| Box::new(e) as BoxedFactoryError)?;
        let compositor = crate::ServoCompositor::new(host, backend);
        drop(layer);
        drop(ns_view);
        return Ok(Box::new(compositor));
    }

    #[cfg(any(target_os = "ios", target_os = "tvos", target_os = "visionos"))]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        let RawWindowHandle::UiKit(uikit) = window else {
            return Err(format!(
                "default_compositor_for_window (uikit): expected UiKit \
                 RawWindowHandle, got {window:?}"
            )
            .into());
        };
        let layer_ptr: *mut std::ffi::c_void = unsafe {
            let ui_view = uikit.ui_view.as_ptr() as *mut AnyObject;
            let layer: *mut AnyObject = msg_send![ui_view, layer];
            if layer.is_null() {
                return Err("UIView.layer returned nil".into());
            }
            layer as *mut std::ffi::c_void
        };
        let backend = unsafe { crate::MacosCALayerBackend::new(&host, layer_ptr) }
            .map_err(|e| Box::new(e) as BoxedFactoryError)?;
        let compositor = crate::ServoCompositor::new(host, backend);
        return Ok(Box::new(compositor));
    }

    #[cfg(target_os = "linux")]
    {
        let RawWindowHandle::Wayland(wl_window) = window else {
            return Err(format!(
                "default_compositor_for_window (linux): expected Wayland \
                 RawWindowHandle, got {window:?}"
            )
            .into());
        };
        let RawDisplayHandle::Wayland(wl_display) = _display else {
            return Err(format!(
                "default_compositor_for_window (linux): expected Wayland \
                 RawDisplayHandle, got {_display:?}"
            )
            .into());
        };
        let backend = unsafe {
            crate::WaylandSubsurfaceBackend::new(
                &host,
                wl_display.display.as_ptr() as *mut _,
                wl_window.surface.as_ptr() as *mut _,
            )
        }
        .map_err(|e| Box::new(e) as BoxedFactoryError)?;
        let compositor = crate::ServoCompositor::new(host, backend);
        return Ok(Box::new(compositor));
    }

    #[cfg(not(any(target_os = "windows", target_vendor = "apple", target_os = "linux")))]
    {
        let _ = (host, window);
        Ok(Box::new(WgpuMasterCaptureBackend::new()))
    }
}

pub fn default_compositor_for_window_or_capture(
    host: HostWgpuContext,
    display: RawDisplayHandle,
    window: RawWindowHandle,
) -> CompositorSelection {
    select_compositor(default_compositor_for_window(host, display, window))
}

fn select_compositor(
    result: Result<Box<dyn PaintCompositor>, BoxedFactoryError>,
) -> CompositorSelection {
    match result {
        Ok(compositor) => match compositor.presentation_route() {
            PresentationRoute::Display => CompositorSelection::Display(compositor),
            PresentationRoute::Capture => CompositorSelection::CaptureFallback {
                compositor,
                cause: None,
            },
        },
        Err(err) => {
            log::warn!(
                "[paint] default_compositor_for_window failed; falling back to \
                 WgpuMasterCaptureBackend: {err}"
            );
            CompositorSelection::CaptureFallback {
                compositor: Box::new(WgpuMasterCaptureBackend::new()),
                cause: Some(err),
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netrender_device::compositor::{Compositor, PresentedFrame, SurfaceKey};

    struct DisplayProbe;

    impl Compositor for DisplayProbe {
        fn declare_surface(&mut self, _: SurfaceKey, _: [f32; 4]) {}
        fn destroy_surface(&mut self, _: SurfaceKey) {}
        fn present_frame(&mut self, _: PresentedFrame<'_>) {}
    }

    impl PaintCompositor for DisplayProbe {
        fn presentation_route(&self) -> PresentationRoute {
            PresentationRoute::Display
        }

        fn presentation_outcome(&self) -> Option<&crate::PresentationOutcome> {
            None
        }

        fn take_presentation_outcome(&mut self) -> Option<crate::PresentationOutcome> {
            None
        }
    }

    #[test]
    fn successful_os_factory_stays_on_display_route() {
        let selected = select_compositor(Ok(Box::new(DisplayProbe)));
        let CompositorSelection::Display(compositor) = selected else {
            panic!("OS compositor was reported as capture fallback");
        };
        assert_eq!(compositor.presentation_route(), PresentationRoute::Display);
    }

    #[test]
    fn capture_only_factory_success_is_not_a_display_route() {
        let selected = select_compositor(Ok(Box::new(WgpuMasterCaptureBackend::new())));
        let CompositorSelection::CaptureFallback { compositor, cause } = selected else {
            panic!("capture backend was reported as display handoff");
        };
        assert!(cause.is_none());
        assert_eq!(compositor.presentation_route(), PresentationRoute::Capture);
        assert!(compositor.presentation_outcome().is_none());
    }

    #[test]
    fn failed_os_construction_keeps_its_reason_with_capture_fallback() {
        let selected = select_compositor(Err("native window rejected".into()));
        let CompositorSelection::CaptureFallback { compositor, cause } = selected else {
            panic!("failed construction was reported as display handoff");
        };
        assert_eq!(cause.unwrap().to_string(), "native window rejected");
        assert_eq!(compositor.presentation_route(), PresentationRoute::Capture);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unsupported_window_handle_reaches_factory_capture_fallback() {
        use raw_window_handle::{WebDisplayHandle, WebWindowHandle};

        let host = pollster::block_on(async {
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
                    label: Some("H10 factory fallback test"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults(),
                    ..Default::default()
                })
                .await
                .expect("device");
            HostWgpuContext::new(device, queue)
        });
        let selected = default_compositor_for_window_or_capture(
            host,
            RawDisplayHandle::Web(WebDisplayHandle::new()),
            RawWindowHandle::Web(WebWindowHandle::new(1)),
        );
        let CompositorSelection::CaptureFallback { compositor, cause } = selected else {
            panic!("unsupported window was reported as display handoff");
        };
        assert_eq!(compositor.presentation_route(), PresentationRoute::Capture);
        assert!(
            cause
                .expect("factory rejection reason")
                .to_string()
                .contains("expected Wayland RawWindowHandle")
        );
    }
}
