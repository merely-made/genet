// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use document_session_api::session_engine::{HostMutation, HostMutationOp, HostTarget};
use netrender::{ColorLoad, SceneOp};

const SIZE: (u32, u32) = (480, 320);

#[test]
#[ignore = "requires an actual GPU for readback and retained Classic lowering"]
fn nested_scroll_reuses_one_clipped_fragment_and_refreshes_paint() {
    let html = include_str!("nested_scroll_fixture.html");
    let engine = LiverySessionEngine::new(OrtetFetcher::local_only());
    let request = SessionSpawnRequest::new("https://nested-scroll.test/")
        .with_body(html)
        .with_viewport(SIZE.0, SIZE.1);
    let mut flat = engine.spawn(&request).unwrap();
    let mut retained = engine.spawn(&request).unwrap();
    let core = RenderCore::boot(NetrenderOptions {
        tile_cache_size: Some(64),
        enable_vello: true,
        ..NetrenderOptions::for_untrusted_content()
    })
    .expect("actual GPU");
    let renderer = core.renderer();
    let adapter = renderer.wgpu_device.core.adapter.get_info();
    eprintln!(
        "nested-scroll adapter={} backend={:?}",
        adapter.name, adapter.backend
    );
    let mut cache = super::nested_scroll::NestedScrollFragment::default();
    let (texture, view) = core.scene_target(SIZE.0, SIZE.1);
    let render = |scene: &Scene| {
        core.rasterize_scaled_into(scene, &view, ColorLoad::Clear(wgpu::Color::WHITE), 1.0)
            .unwrap();
        let frame = core.read_rgba8_texture(&texture, SIZE.0, SIZE.1).unwrap();
        assert!(!frame.is_blank());
        frame
    };
    let mutate = HostMutation {
        target: HostTarget::Id("nested-row-5".into()),
        op: HostMutationOp::SetAttribute {
            name: "style".into(),
            value: "background: #dc245b".into(),
        },
    };

    let mut last = 0.0;
    let mut retained_id = None;
    let mut before_mutation = None;
    let mut outside = None;
    let mut layout_generation = None;
    let mut paint_generation = None;
    for (index, offset) in [0.0, 13.25, 43.5, 82.75, 126.5, 126.5, 153.25, 126.5]
        .into_iter()
        .enumerate()
    {
        if index == 5 {
            for lane in [&mut flat, &mut retained] {
                assert_eq!(
                    lane.apply_host_mutations(std::slice::from_ref(&mutate))
                        .unwrap()
                        .applied,
                    1
                );
            }
        }
        for lane in [&mut flat, &mut retained] {
            assert_eq!(
                lane.scroll_at(180.0, 115.0, 0.0, offset - last),
                offset != last
            );
        }
        last = offset;
        let control = render(&flat.try_frame(SIZE.0, SIZE.1).unwrap());
        let session = retained
            .as_any()
            .downcast_mut::<LiveryDocumentSession>()
            .unwrap();
        let scene = session
            .retained_nested_frame(SIZE.0, SIZE.1, |paint, scroll| {
                assert_eq!(scroll, (0.0, offset));
                cache.scene(renderer, paint, scroll)
            })
            .expect("one ordinary overflow:auto scrollport is retained");
        let placements: Vec<_> = scene
            .ops
            .iter()
            .enumerate()
            .filter_map(|(index, op)| match op {
                SceneOp::Fragment(placement) => Some((index, placement)),
                _ => None,
            })
            .collect();
        let [(placement_index, placement)] = placements.as_slice() else {
            panic!("one retained scrollport fragment");
        };
        assert!(matches!(
            scene.ops[placement_index - 1],
            SceneOp::PushLayer(_)
        ));
        assert!(matches!(scene.ops[placement_index + 1], SceneOp::PopLayer));
        assert_eq!(*retained_id.get_or_insert(placement.id), placement.id);
        assert_eq!(session.document().scroll(), (0.0, 0.0));
        assert_eq!(
            *layout_generation.get_or_insert(session.document().layout_generation()),
            session.document().layout_generation()
        );
        let current_paint = session.document().generation();
        let start_generation = *paint_generation.get_or_insert(current_paint);
        assert_eq!(
            current_paint - start_generation,
            u64::from(index >= 5),
            "warm scroll must skip Livery paint emission"
        );
        let frame = render(&scene);
        assert!(
            control.rgba == frame.rgba,
            "capture differs at offset {offset}, frame {index}"
        );
        let outside_samples = [(0, 0), (60, 20), (32, 114), (60, 265)]
            .map(|(x, y)| &frame.rgba[(y * SIZE.0 as usize + x) * 4..][..4]);
        let outside_samples = outside_samples.map(<[u8; 4]>::try_from).map(Result::unwrap);
        assert_eq!(
            *outside.get_or_insert(outside_samples),
            outside_samples,
            "stationary paint changed"
        );

        let expected_lowers = if index >= 5 { 2 } else { 1 };
        assert_eq!(renderer.fragment_lower_count(), Some(expected_lowers));
        assert_eq!(cache.translations(), expected_lowers);
        if index == 4 {
            before_mutation = Some(frame.digest());
        }
        if index == 5 {
            assert_ne!(
                before_mutation,
                Some(frame.digest()),
                "the mutation is visible"
            );
        }
        if let Some(directory) = std::env::var_os("ORTET_NESTED_SCROLL_EVIDENCE") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            for (name, pixels) in [("flat", &control.rgba), ("retained", &frame.rgba)] {
                let path = directory.join(format!("{index:02}-{name}.png"));
                let mut encoder =
                    png::Encoder::new(std::fs::File::create(path).unwrap(), SIZE.0, SIZE.1);
                encoder.set_color(png::ColorType::Rgba);
                let mut writer = encoder.write_header().unwrap();
                writer.write_image_data(pixels).unwrap();
                writer.finish().unwrap();
            }
        }
        eprintln!(
            "nested-scroll frame={index} offset={offset} digest={:016x} paint_generation={current_paint} fragment_lowers={expected_lowers}",
            frame.digest()
        );
    }

    // An ordinary frame after placement-only input must flush deferred flat paint.
    for lane in [&mut flat, &mut retained] {
        assert!(lane.scroll_at(180.0, 115.0, 0.0, 18.25));
    }
    let fresh_flat = render(&flat.try_frame(SIZE.0, SIZE.1).unwrap());
    let fallback = render(&retained.try_frame(SIZE.0, SIZE.1).unwrap());
    assert!(fresh_flat.rgba == fallback.rgba);
    assert_eq!(renderer.fragment_lower_count(), Some(2));

    // An extra layer inside the same scrollport must use ordinary painting.
    let add_layer = HostMutation {
        target: HostTarget::Id("nested-row-5".into()),
        op: HostMutationOp::SetAttribute {
            name: "style".into(),
            value: "background: #dc245b; opacity: .5".into(),
        },
    };
    for lane in [&mut flat, &mut retained] {
        assert_eq!(
            lane.apply_host_mutations(std::slice::from_ref(&add_layer))
                .unwrap()
                .applied,
            1,
        );
    }
    let session = retained
        .as_any()
        .downcast_mut::<LiveryDocumentSession>()
        .unwrap();
    assert!(
        session
            .retained_nested_frame(SIZE.0, SIZE.1, |paint, scroll| {
                cache.scene(renderer, paint, scroll)
            })
            .is_none()
    );
    let control = render(&flat.try_frame(SIZE.0, SIZE.1).unwrap());
    let fallback = render(&retained.try_frame(SIZE.0, SIZE.1).unwrap());
    assert!(control.rgba == fallback.rgba);
    assert_eq!(renderer.fragment_lower_count(), Some(2));
    cache.clear(Some(renderer));
}
