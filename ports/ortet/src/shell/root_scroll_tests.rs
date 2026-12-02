// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use document_session_api::session_engine::{HostMutation, HostMutationOp, HostTarget};
use genet_documents::LiveryDocumentSession;
use netrender::ColorLoad;

const SIZE: (u32, u32) = (480, 320);

fn long_document() -> String {
    use std::fmt::Write as _;
    let mut html = String::from(
        r#"<!doctype html><style>
html, body { margin: 0; background: #ece5d8 }
section { margin-bottom: 4px; width: 72%; height: 28px; background: #15545d }
section:nth-child(even) { width: 54%; background: #94602a }
</style><main>
"#,
    );
    for index in 0..900 {
        writeln!(html, r#"<section id="row-{index}"></section>"#).unwrap();
    }
    html.push_str("</main>\n");
    html
}

#[test]
#[ignore = "requires an actual GPU for readback and retained Classic lowering"]
fn long_root_scroll_reuses_fragment_matches_flat_pixels_and_refreshes_paint() {
    let html = long_document();
    let engine = LiverySessionEngine::new(OrtetFetcher::local_only());
    let request = SessionSpawnRequest::new("https://scroll.test/")
        .with_body(&html)
        .with_viewport(SIZE.0, SIZE.1);
    let mut retained = engine.spawn(&request).unwrap();
    let mut flat = engine.spawn(&request).unwrap();
    let core = RenderCore::boot(NetrenderOptions {
        tile_cache_size: Some(64),
        enable_vello: true,
        ..NetrenderOptions::for_untrusted_content()
    })
    .expect("actual GPU");
    let renderer = core.renderer();
    let adapter = renderer.wgpu_device.core.adapter.get_info();
    eprintln!(
        "root-scroll adapter={} backend={:?}",
        adapter.name, adapter.backend
    );
    let mut cache = super::root_scroll::RootScrollFragment::default();
    let (texture, view) = core.scene_target(SIZE.0, SIZE.1);
    let render = |scene: &Scene| {
        let start = Instant::now();
        core.rasterize_scaled_into(scene, &view, ColorLoad::Clear(wgpu::Color::WHITE), 1.0)
            .unwrap();
        let submit = start.elapsed().as_micros();
        let frame = core.read_rgba8_texture(&texture, SIZE.0, SIZE.1).unwrap();
        assert!(!frame.is_blank());
        (frame, submit)
    };
    let mutate = HostMutation {
        target: HostTarget::Id("row-15".into()),
        op: HostMutationOp::SetAttribute {
            name: "style".into(),
            value: "background: #dc245b".into(),
        },
    };
    let mut previous = 0.0;
    let mut retained_id = None;
    let mut before_mutation = None;
    let mut layout_generation = None;
    for (index, offset) in [0.0, 63.5, 157.0, 321.0, 512.0, 480.0, 480.0, 512.0, 480.0]
        .into_iter()
        .enumerate()
    {
        let mutated = index >= 6;
        if index == 6 {
            assert_eq!(
                flat.apply_host_mutations(std::slice::from_ref(&mutate))
                    .unwrap()
                    .applied,
                1
            );
            assert_eq!(
                retained
                    .apply_host_mutations(std::slice::from_ref(&mutate))
                    .unwrap()
                    .applied,
                1
            );
        }
        assert_eq!(flat.scroll_by(0.0, offset - previous), offset != previous);
        assert_eq!(
            retained.scroll_by(0.0, offset - previous),
            offset != previous
        );
        previous = offset;

        let start = Instant::now();
        let control = flat.try_frame(SIZE.0, SIZE.1).unwrap();
        let flat_build = start.elapsed().as_micros();
        let (flat_pixels, flat_submit) = render(&control);

        let start = Instant::now();
        let session = retained
            .as_any()
            .downcast_mut::<LiveryDocumentSession>()
            .unwrap();
        let scene = session
            .retained_root_frame(SIZE.0, SIZE.1, |paint, scroll| {
                cache.scene(renderer, paint, scroll, SIZE)
            })
            .expect("the fixture must hit the retained root path");
        assert_eq!(
            *layout_generation.get_or_insert(session.document().layout_generation()),
            session.document().layout_generation(),
            "scroll and the color patch both reuse layout",
        );
        let retained_build = start.elapsed().as_micros();
        let [
            netrender::SceneOp::Rect(_),
            netrender::SceneOp::Fragment(placement),
        ] = scene.ops.as_slice()
        else {
            panic!("viewport fill followed by exactly one retained fragment");
        };
        assert_eq!(*retained_id.get_or_insert(placement.id), placement.id);
        assert_eq!(session.document().scroll(), (0.0, offset));
        let (retained_pixels, retained_submit) = render(&scene);
        assert!(
            flat_pixels.rgba == retained_pixels.rgba,
            "capture at offset {offset}, frame {index}"
        );
        let expected_lowers = if mutated { 2 } else { 1 };
        assert_eq!(renderer.fragment_lower_count(), Some(expected_lowers));
        assert_eq!(cache.translations(), expected_lowers);
        if index == 5 {
            before_mutation = Some(retained_pixels.digest());
        }
        if index == 6 {
            assert_ne!(
                Some(retained_pixels.digest()),
                before_mutation,
                "the visible paint changed"
            );
        }
        if let Some(directory) = std::env::var_os("ORTET_ROOT_SCROLL_EVIDENCE") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            for (lane, frame) in [("flat", &flat_pixels), ("retained", &retained_pixels)] {
                let path = directory.join(format!("{index:02}-{lane}.png"));
                let mut encoder =
                    png::Encoder::new(std::fs::File::create(path).unwrap(), SIZE.0, SIZE.1);
                encoder.set_color(png::ColorType::Rgba);
                let mut writer = encoder.write_header().unwrap();
                writer.write_image_data(&frame.rgba).unwrap();
                writer.finish().unwrap();
            }
        }
        eprintln!(
            "root-scroll frame={index} offset={offset} mutated={mutated} digest={:016x} fragment_lowers={expected_lowers} flat_scene_us={flat_build} retained_scene_us={retained_build} flat_submit_us={flat_submit} retained_submit_us={retained_submit}",
            retained_pixels.digest(),
        );
    }
    cache.clear(Some(renderer));
}
