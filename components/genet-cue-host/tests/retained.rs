#![cfg(not(target_arch = "wasm32"))]
use document_session_api::{DocumentA11yAction, DocumentA11yRole};
use genet_cue::*;
#[cfg(target_os = "macos")]
use std::time::Instant;
use std::{sync::Arc, time::Duration};
use webcue::*;
#[cfg(target_os = "macos")]
use wgpu_cue::*;

fn drain(s: &mut dyn Surface) -> Vec<Envelope> {
    std::iter::from_fn(|| s.poll_event()).collect()
}
fn projection(s: &mut dyn Surface) -> (PublicationKey, DocumentA11yProjection) {
    s.advance(Duration::ZERO).unwrap();
    drain(s)
        .into_iter()
        .find_map(|e| match e.event {
            Event::Semantics {
                publication,
                payload: SemanticPayload::Snapshot(p),
            } => Some((publication, p)),
            _ => None,
        })
        .expect("semantic publication")
}
#[test]
#[ignore = "requires a real native wgpu adapter; run explicitly"]
fn retained_link_activates_once() {
    let core = Arc::new(
        genet_render_host::RenderCore::boot(netrender::NetrenderOptions {
            tile_cache_size: Some(32),
            enable_vello: true,
            ..Default::default()
        })
        .unwrap(),
    );
    let mut surface = GenetSurface::new(
        Scope {
            owner: 1,
            generation: 1,
        },
        Viewport {
            width: 320,
            height: 200,
            scale: 1.0,
        },
        "https://held.test/start".into(),
        r#"<a href="/next">Next</a>"#.into(),
        HeldResources::default(),
        core,
    )
    .unwrap();
    assert!(matches!(
        surface.request(
            RequestId(1),
            Command::Inspect(document::InspectionField::Headings)
        ),
        Err(Error::Unsupported(_))
    ));
    assert!(drain(&mut surface).is_empty());
    surface
        .request(RequestId(1), Command::SetSemantics(true))
        .unwrap();
    let (publication, tree) = projection(&mut surface);
    let link = tree
        .nodes()
        .iter()
        .find(|node| node.role == DocumentA11yRole::Link && node.name.as_deref() == Some("Next"))
        .expect("published link");
    assert!(link.actions.contains(&DocumentA11yAction::Click));
    let click = SemanticAction::Document {
        publication,
        action: DocumentA11yActionRequest {
            revision: tree.revision(),
            target: link.id,
            action: DocumentA11yAction::Click,
            data: None,
        },
    };
    for (target, revision) in [
        (link.id, tree.revision() + 1),
        (tree.root(), tree.revision()),
    ] {
        let result = surface.semantic_action(SemanticAction::Document {
            publication,
            action: DocumentA11yActionRequest {
                revision,
                target,
                action: DocumentA11yAction::Click,
                data: None,
            },
        });
        if target == link.id {
            assert_eq!(
                result,
                Err(Error::Document(document::DocumentIssue::TargetChanged))
            );
        } else {
            assert!(matches!(
                result,
                Err(Error::Document(document::DocumentIssue::ActionUnavailable(
                    _
                )))
            ));
        }
        assert!(drain(&mut surface).is_empty());
    }
    surface.semantic_action(click.clone()).unwrap();
    let destinations: Vec<_> = drain(&mut surface)
        .into_iter()
        .filter_map(|event| match event.event {
            Event::NavigationRequested { address } => Some(address),
            _ => None,
        })
        .collect();
    assert_eq!(destinations, ["https://held.test/next"]);
    assert_eq!(surface.semantic_action(click), Err(Error::Stale));
    assert!(drain(&mut surface).is_empty());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a real native wgpu adapter; run explicitly"]
fn real_genet_receiver_lifecycle_ime_and_pixels() {
    let core = Arc::new(
        genet_render_host::RenderCore::boot(netrender::NetrenderOptions {
            tile_cache_size: Some(32),
            enable_vello: true,
            ..Default::default()
        })
        .unwrap(),
    );
    let host = GpuHost::new(core.device().clone(), core.queue().clone()).unwrap();
    let viewport = Viewport {
        width: 320,
        height: 200,
        scale: 1.,
    };
    let scope = Scope {
        owner: 0x1_0000_0000_0000_0000,
        generation: 1,
    };
    let mut s=GenetSurface::new(scope,viewport,"cue:test".into(),"<html><body style='background:#204080'><label for='name'>Name</label><input id='name' value='hello'><p>Cue retained proof</p></body></html>".into(),HeldResources::default(),core.clone()).unwrap();
    assert_eq!(s.capabilities().presentation, PresentationMode::HostDevice);
    assert_eq!(s.capabilities().identity.version, None);
    let key = s
        .request(RequestId(1), Command::SetSemantics(true))
        .unwrap();
    s.advance(Duration::ZERO).unwrap();
    let events = drain(&mut s);
    let semantic_position = events
        .iter()
        .position(|e| matches!(e.event, Event::Semantics { .. }))
        .unwrap();
    let completed_position = events
        .iter()
        .position(|e| matches!(e.event,Event::Completed {request,result:Ok(_)} if request==key))
        .unwrap();
    assert!(semantic_position < completed_position);
    let (pubkey, p) = events
        .into_iter()
        .find_map(|e| match e.event {
            Event::Semantics {
                publication,
                payload: SemanticPayload::Snapshot(p),
            } => Some((publication, p)),
            _ => None,
        })
        .unwrap();
    let field = p
        .nodes()
        .iter()
        .find(|n| n.role == DocumentA11yRole::TextField)
        .unwrap();
    let focus = SemanticAction::Document {
        publication: pubkey,
        action: DocumentA11yActionRequest {
            revision: p.revision(),
            target: field.id,
            action: DocumentA11yAction::Focus,
            data: None,
        },
    };
    s.semantic_action(focus.clone()).unwrap();
    assert_eq!(s.semantic_action(focus).unwrap_err(), Error::Stale);
    s.input(Input::Document(SessionInput::Ime(SessionIme::Enabled)))
        .unwrap();
    s.input(Input::Document(SessionInput::Ime(SessionIme::Preedit {
        text: "世界".into(),
        selection: Some((0, 6)),
    })))
    .unwrap();
    s.input(Input::Document(SessionInput::Ime(SessionIme::Commit(
        "世界".into(),
    ))))
    .unwrap();
    let (_, p) = projection(&mut s);
    assert!(
        p.nodes()
            .iter()
            .any(|n| n.value.as_deref().is_some_and(|v| v.contains("世界"))),
        "IME commit did not reach retained value: {:?}",
        p.nodes()
    );
    let mut presenter = Presenter::default();
    let mut importer = GraftMetalImporter;
    let deadline = Instant::now() + Duration::from_secs(30);
    let texture = loop {
        s.advance(Duration::ZERO).unwrap();
        drain(&mut s);
        if let Some(f) = presenter
            .present(&host, Source::HostDevice(&mut s), viewport, &mut importer)
            .unwrap()
        {
            break f.texture.clone();
        }
        assert!(
            Instant::now() < deadline,
            "Genet never published a qualified frame"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    let mut pixels = core.start_rgba8_readback(&texture, 320, 200).unwrap();
    let frame = loop {
        core.device().poll(wgpu::PollType::Poll).unwrap();
        if let Some(r) = pixels.poll() {
            break r.unwrap();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(
        frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0].abs_diff(32) < 3
                && px[1].abs_diff(64) < 3
                && px[2].abs_diff(128) < 3
                && px[3] == 255)
            .count()
            > 1000,
        "expected blue background missing"
    );
    eprintln!(
        "Genet: qualified 320x200 GPU frame, {} bytes; retained IME commit and stale action refusal passed",
        frame.rgba.len()
    );
    s.request(RequestId(2),Command::LoadHtml {address:"cue:alpha".into(),html:"<html><body style='margin:0;background:transparent'><div style='width:100px;height:100px;background:rgba(255,0,0,0.5)'></div></body></html>".into()}).unwrap();
    let alpha_texture = loop {
        s.advance(Duration::ZERO).unwrap();
        drain(&mut s);
        if let Some(f) = presenter
            .present(&host, Source::HostDevice(&mut s), viewport, &mut importer)
            .unwrap()
            && f.texture != &texture
        {
            break f.texture.clone();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    };
    let mut readback = core.start_rgba8_readback(&alpha_texture, 320, 200).unwrap();
    let alpha_pixels = loop {
        core.device().poll(wgpu::PollType::Poll).unwrap();
        if let Some(r) = readback.poll() {
            break r.unwrap();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    };
    let sample = &alpha_pixels.rgba[(50 * 320 + 50) * 4..(50 * 320 + 50) * 4 + 4];
    eprintln!("Genet top-level canvas sample: {sample:?}");
    assert!(
        sample[0] == 255
            && sample[1].abs_diff(127) < 3
            && sample[2].abs_diff(127) < 3
            && sample[3] == 255,
        "expected translucent red over the top-level white Canvas"
    );
    let uncovered = &alpha_pixels.rgba[(150 * 320 + 200) * 4..][..4];
    assert_eq!(uncovered, [255, 255, 255, 255]);
    s.request(RequestId(3), Command::Reload).unwrap();
    s.retire().unwrap();
    assert!(drain(&mut s).iter().any(|e| matches!(
        e.event,
        Event::Completed {
            result: Err(Error::Retired),
            ..
        }
    )));
    assert_eq!(
        s.input(Input::Document(SessionInput::Focus(true)))
            .unwrap_err(),
        Error::Retired
    );
    let mut flood = GenetSurface::new(
        Scope {
            owner: 9182,
            generation: 1,
        },
        viewport,
        "cue:flood".into(),
        "<p>initial</p>".into(),
        HeldResources::default(),
        core.clone(),
    )
    .unwrap();
    for id in 1..=128 {
        flood
            .request(
                RequestId(id),
                Command::LoadHtml {
                    address: format!("cue:{id}"),
                    html: "<p>replacement</p>".into(),
                },
            )
            .unwrap();
    }
    assert_eq!(
        flood.request(RequestId(129), Command::Reload),
        Err(Error::Backpressure)
    );
    let mut completed = 0;
    for _ in 0..140 {
        flood.advance(Duration::ZERO).unwrap();
        completed += drain(&mut flood)
            .into_iter()
            .filter(|e| matches!(e.event, Event::Completed { result: Ok(_), .. }))
            .count();
        if completed == 128 {
            break;
        }
    }
    assert_eq!(
        completed, 128,
        "accepted navigation work deadlocked behind observation reservations"
    );
    flood.retire().unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a real native wgpu adapter; run explicitly"]
fn scene_rasterizer_preserves_straight_alpha_and_transparent_clear() {
    let core = genet_render_host::RenderCore::boot(netrender::NetrenderOptions {
        enable_vello: true,
        tile_cache_size: Some(32),
        ..Default::default()
    })
    .unwrap();
    let host = GpuHost::new(core.device().clone(), core.queue().clone()).unwrap();
    let viewport = Viewport {
        width: 64,
        height: 64,
        scale: 1.0,
    };
    let context = host.context(viewport).unwrap();
    let mut rasterizer =
        genet_cue::SceneRasterizer::new(core.renderer().wgpu_device.core.clone()).unwrap();
    let mut scene = netrender::Scene::new(64, 64);
    scene.push_rect(0.0, 0.0, 32.0, 32.0, [1.0, 0.0, 0.0, 0.5]);
    let stamp = FrameStamp {
        scope: Scope {
            owner: 71,
            generation: 1,
        },
        allocation_epoch: 0,
        content_revision: 1,
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let frame = loop {
        if let Rendered::Changed(frame) = rasterizer.render(&context, &scene, stamp).unwrap() {
            break frame;
        }
        assert!(
            Instant::now() < deadline,
            "rasterizer did not publish a frame"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(frame.alpha, Alpha::Straight);
    assert_eq!(frame.encoding, Encoding::Srgb);
    let mut readback = core.start_rgba8_readback(&frame.texture, 64, 64).unwrap();
    let pixels = loop {
        core.device().poll(wgpu::PollType::Poll).unwrap();
        if let Some(result) = readback.poll() {
            break result.unwrap();
        }
        assert!(Instant::now() < deadline, "readback did not complete");
        std::thread::sleep(Duration::from_millis(2));
    };
    let red = &pixels.rgba[(16 * 64 + 16) * 4..][..4];
    let clear = &pixels.rgba[(48 * 64 + 48) * 4..][..4];
    eprintln!("Classic straight-alpha sample: {red:?}; transparent clear: {clear:?}");
    assert!(red[0] == 255 && red[1] == 0 && red[2] == 0 && red[3].abs_diff(128) < 3);
    assert_eq!(clear, [0, 0, 0, 0]);
}
