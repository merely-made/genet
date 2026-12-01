// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use std::path::PathBuf;
use std::time::Duration;
use winit::platform::x11::EventLoopBuilderExtX11;

struct TargetProbe {
    app: Ortet,
    deadline: Instant,
    resize_requested: bool,
    steady_frames: u32,
    resized_frames: u32,
    resized_extent: Option<(u32, u32)>,
    recovered_frames: u32,
    initial_generation: Option<u64>,
    before_loss: Option<u64>,
    evidence: PathBuf,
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
                assert_eq!(Some(self.capture("recovered")), self.before_loss);
                event_loop.exit();
                return;
            }
        } else if size != (320, 240) {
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
            assert_eq!(size, (320, 240));
            assert_eq!(created, 1, "same-size redraw allocated another target");
            self.steady_frames += 1;
            if self.steady_frames == 3 && !self.resize_requested {
                self.resize_requested = true;
                self.capture("steady");
                // Have the compositor send the native resize event.
                self.app.window.as_ref().unwrap().set_maximized(true);
                return;
            }
            if self.resize_requested {
                return;
            }
        }
        self.app.request_redraw();
    }

    fn capture(&self, name: &str) -> u64 {
        let presenter = &self.app.presenter;
        let path = self.evidence.join(format!("{name}.png"));
        receipt::capture(
            presenter.surface(),
            presenter.view(),
            self.app.width,
            self.app.height,
            &path,
        )
        .expect("read back the same capture path as the CLI")
        .digest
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
    let saved = std::env::var_os("ORTET_TARGET_EVIDENCE").map(PathBuf::from);
    let evidence = saved.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("ortet-target-receipt-{}", std::process::id()))
    });
    std::fs::create_dir_all(&evidence).unwrap();
    let path = evidence.join("fixture.html");
    // Integer-aligned solid fills make the byte comparison independent of
    // GPU edge coverage variation across renderer generations.
    std::fs::write(
        &path,
        r#"<!doctype html><style>
            body { margin: 0; background: navy }
            section { margin: 16px; width: 144px; height: 80px; background: teal }
            div { position: absolute; left: 86px; top: 51px; width: 160px; height: 60px; background: coral }
        </style><section></section><div></div>"#,
    )
    .unwrap();
    let crate::args::Invocation::Run(config) = crate::args::parse([
        "--url".to_owned(),
        path.to_string_lossy().into_owned(),
        "--size".to_owned(),
        "320x240".to_owned(),
    ])
    .unwrap() else {
        unreachable!()
    };
    let fetch = OrtetFetcher::local_only();
    let engine = make_engine(config.engine, fetch).unwrap();
    let session = spawn(engine.as_ref(), &config.address, config.size).unwrap();
    let core = Arc::new(
        RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(64),
            enable_vello: true,
            ..NetrenderOptions::for_untrusted_content()
        })
        .expect("actual GPU"),
    );
    let mut event_loop = EventLoop::builder()
        .with_any_thread(true)
        .build()
        .expect("actual Linux display session");
    let mut probe = TargetProbe {
        app: Ortet::new(
            *config,
            engine,
            session,
            ScriptWake::new(),
            Presenter::new(core),
        ),
        deadline: Instant::now() + Duration::from_secs(20),
        resize_requested: false,
        steady_frames: 0,
        resized_frames: 0,
        resized_extent: None,
        recovered_frames: 0,
        initial_generation: None,
        before_loss: None,
        evidence,
    };
    event_loop.run_app_on_demand(&mut probe).unwrap();
    assert_eq!(probe.app.failure, None);
    assert!(probe.steady_frames >= 3);
    assert_eq!(probe.resized_frames, 3);
    assert_eq!(probe.recovered_frames, 3);
    assert_eq!(probe.app.presenter.allocations(), 3);
    if saved.is_none() {
        std::fs::remove_dir_all(probe.evidence).unwrap();
    }
}
