// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use std::path::PathBuf;
use std::time::Duration;
#[cfg(target_os = "linux")]
use winit::platform::x11::EventLoopBuilderExtX11;

struct TargetProbe {
    app: Ortet,
    deadline: Instant,
    resize_requested: bool,
    initial_extent: Option<(u32, u32)>,
    steady_frames: u32,
    resized_frames: u32,
    resized_extent: Option<(u32, u32)>,
    recovered_frames: u32,
    initial_generation: Option<u64>,
    before_loss: Option<u64>,
    evidence: PathBuf,
    scripted: bool,
}

impl TargetProbe {
    fn after_frame(&mut self, event_loop: &dyn ActiveEventLoop) {
        let host = self.app.presenter.surface();
        let generation = host.core().generation();
        if self.initial_generation.is_none()
            || (self.recovered_frames == 0 && self.before_loss.is_some())
        {
            let adapter = host.renderer().wgpu_device.core.adapter.get_info();
            eprintln!(
                "ortet-target adapter={} backend={:?}",
                adapter.name, adapter.backend
            );
        }
        let initial = *self.initial_generation.get_or_insert(generation);
        let size = (self.app.width, self.app.height);
        let initial_extent = *self.initial_extent.get_or_insert(size);
        let texture = self.app.presenter.view().texture();
        let created = self.app.presenter.allocations();
        assert_eq!((texture.width(), texture.height()), size);
        eprintln!(
            "ortet-target frame={} extent={size:?} generation={generation} allocations={created}",
            self.app.frames
        );

        if generation != initial {
            assert_eq!(Some(size), self.resized_extent);
            assert_eq!(created, 3, "exactly one replacement on device recovery");
            self.recovered_frames += 1;
            if self.recovered_frames == 3 {
                let recovered = self.capture("recovered");
                if self.scripted {
                    assert_ne!(
                        Some(recovered),
                        self.before_loss,
                        "the restored canvas draws a new color"
                    );
                    #[cfg(feature = "scripted")]
                    self.check_next_document(size);
                } else {
                    assert_eq!(Some(recovered), self.before_loss);
                }
                event_loop.exit();
                return;
            }
        } else if size != initial_extent {
            assert_eq!(*self.resized_extent.get_or_insert(size), size);
            assert_eq!(created, 2, "exactly one replacement on resize");
            self.resized_frames += 1;
            if self.resized_frames == 3 {
                self.before_loss = Some(self.capture("resized"));
                let core = self.app.presenter.surface().core();
                core.device().destroy();
                let deadline = Instant::now() + Duration::from_secs(5);
                while core.device_failure().is_none() {
                    assert!(
                        Instant::now() < deadline,
                        "device loss callback did not arrive"
                    );
                    let _ = core.device().poll(wgpu::PollType::Poll);
                    std::thread::yield_now();
                }
                assert_eq!(
                    core.device_failure().unwrap().reason,
                    wgpu::DeviceLostReason::Destroyed
                );
                return; // Genet's installed loss subscription requests redraw.
            }
        } else {
            assert_eq!(created, 1, "same-size redraw allocated another target");
            self.steady_frames += 1;
            if self.steady_frames == 3 && !self.resize_requested {
                self.resize_requested = true;
                self.capture("steady");
                // Have the compositor send the native resize event.
                let window = self.app.window.as_ref().unwrap();
                if self.scripted {
                    let size = winit::dpi::PhysicalSize::new(size.0 + 128, size.1 + 64);
                    if let Some(applied) = window.request_surface_size(size.into()) {
                        // Wayland can apply the requested size immediately. In
                        // that case winit returns it instead of a resize event.
                        let id = window.id();
                        self.app.window_event(event_loop, id, WindowEvent::SurfaceResized(applied));
                    }
                } else {
                    window.set_maximized(true);
                }
                return;
            }
            if self.resize_requested {
                return;
            }
        }
        self.app.request_redraw();
    }

    #[cfg(feature = "scripted")]
    fn check_next_document(&self, size: (u32, u32)) {
        let slot = self.app.presenter.webgl();
        let host = slot.lock().unwrap().as_ref().unwrap().clone();
        let core = self.app.presenter.surface().core();
        assert!(host.matches_device(core.device(), core.queue()));
        assert_eq!(host.live_contexts(), 1);
        let next = spawn(self.app.engine.as_ref(), &self.app.address, size)
            .expect("open another document using the live engine");
        assert_eq!(host.live_contexts(), 2, "new page uses the replacement device");
        drop(next);
    }

    fn capture(&self, name: &str) -> u64 {
        let presenter = &self.app.presenter;
        let path = self.evidence.join(format!("{name}.png"));
        let frame = receipt::capture(
            presenter.surface(),
            presenter.view(),
            self.app.width,
            self.app.height,
            &path,
        )
        .expect("read back the same capture path as the CLI");
        if self.scripted {
            let mut png =
                png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
                    .read_info()
                    .unwrap();
            let mut bytes = vec![0; png.output_buffer_size().unwrap()];
            let info = png.next_frame(&mut bytes).unwrap();
            let pixel = (16 * info.width as usize + 16) * 4;
            let expected = if name == "recovered" {
                [0, 255, 0, 255]
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(
                &bytes[pixel..pixel + 4],
                &expected,
                "{name} WebGL drawing buffer"
            );
        }
        frame.digest
    }
}

impl ApplicationHandler for TargetProbe {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.app.can_create_surfaces(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let previous = self.app.frames;
        self.app.window_event(event_loop, window_id, event);
        if self.app.frames != previous {
            self.after_frame(event_loop);
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.app.about_to_wait(event_loop);
        if Instant::now() >= self.deadline {
            event_loop.exit();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        }
    }
}

#[test]
#[ignore = "requires an actual native window and GPU"]
fn native_viewport_target_reuses_steady_frames_and_replaces_after_resize_and_loss() {
    run_target_probe("livery");
}

pub(super) fn run_target_probe(engine: &str) {
    let scripted = engine != "livery";
    let saved = std::env::var_os("ORTET_TARGET_EVIDENCE").map(PathBuf::from);
    let evidence = saved.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!(
            "ortet-target-receipt-{}-{scripted}",
            std::process::id()
        ))
    });
    std::fs::create_dir_all(&evidence).unwrap();
    let path = evidence.join("fixture.html");
    // Integer-aligned solid fills make the byte comparison independent of
    // GPU edge coverage variation across renderer generations.
    std::fs::write(
        &path,
        if scripted { include_str!("../../tests/native/webgl_recovery.html") } else { r#"<!doctype html><style>
            body { margin: 0; background: navy }
            section { margin: 16px; width: 144px; height: 80px; background: teal }
            div { position: absolute; left: 86px; top: 51px; width: 160px; height: 60px; background: coral }
        </style><section></section><div></div>"# },
    )
    .unwrap();
    let crate::args::Invocation::Run(config) = crate::args::parse([
        "--url".to_owned(),
        path.to_string_lossy().into_owned(),
        "--engine".to_owned(),
        engine.to_owned(),
        "--size".to_owned(),
        "320x240".to_owned(),
    ])
    .unwrap() else {
        unreachable!()
    };
    let fetch = OrtetFetcher::local_only();
    let core = Arc::new(
        RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(64),
            enable_vello: true,
            ..NetrenderOptions::for_untrusted_content()
        })
        .expect("actual GPU"),
    );
    let presenter = Presenter::new(core);
    let wake = ScriptWake::new();
    #[cfg(feature = "scripted")]
    let window_metrics = script_runtime_api::SharedWindowMetrics::default();
    let engine = make_engine_with_wake(
        config.engine,
        fetch,
        wake.clone(),
        #[cfg(feature = "scripted")]
        Some(presenter.graphics(config.canvas_gpu)),
        #[cfg(feature = "scripted")]
        config.rtc_bind,
        #[cfg(feature = "scripted")]
        window_metrics.clone(),
        #[cfg(not(feature = "scripted"))]
        (),
    )
    .unwrap();
    let session = initial_session(engine.as_ref(), &config).unwrap();
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "linux")]
    builder.with_any_thread(true);
    let mut event_loop = builder.build().expect("actual native display session");
    let mut probe = TargetProbe {
        app: Ortet::new(
            *config, engine, session, wake, presenter,
            #[cfg(feature = "scripted")]
            window_metrics,
        ),
        deadline: Instant::now() + Duration::from_secs(20),
        resize_requested: false,
        initial_extent: None,
        steady_frames: 0,
        resized_frames: 0,
        resized_extent: None,
        recovered_frames: 0,
        initial_generation: None,
        before_loss: None,
        evidence,
        scripted,
    };
    event_loop
        .run_on_demand_ext()
        .expect("desktop winit runs on demand")
        .run_app_on_demand(&mut probe)
        .unwrap();
    assert_eq!(probe.app.failure, None);
    assert!(probe.steady_frames >= 3);
    assert_eq!(probe.resized_frames, 3);
    assert_eq!(probe.recovered_frames, 3);
    assert_eq!(probe.app.presenter.allocations(), 3);
    if saved.is_none() {
        std::fs::remove_dir_all(probe.evidence).unwrap();
    }
}
