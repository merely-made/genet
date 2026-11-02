// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDomMut, QualName};
use paint_list_api::PaintList;

#[cfg(feature = "image-decode")]
#[test]
fn retained_image_layout_and_paint_share_pixels_across_frames() {
    use crate::ImageSourceLookup as _;
    use std::sync::Arc;

    let blue = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut png = Vec::new();
    blue.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode image fixture");
    let mut document = LiveryDocument::new(
        ScriptedDom::from_serialized_document(
            "<html><body><div style='height:400px'><img src='shared.png'></div></body></html>",
        ),
        StyleSet::cambium(&["body { margin: 0; }"]),
        Device::screen(160.0, 120.0),
    );
    document.set_image_resource("shared.png", png.clone());
    let first = document.frame(160, 120).expect("first frame");
    let first_pixels = &first.images()[0].data;
    let layout_pixels = document
        .image_sources
        .decoded("shared.png")
        .expect("layout decode");
    assert_eq!((layout_pixels.width, layout_pixels.height), (2, 3));
    assert!(Arc::ptr_eq(first_pixels, &layout_pixels.data));

    let cached = document.frame(160, 120).expect("cached frame");
    assert!(Arc::ptr_eq(first_pixels, &cached.images()[0].data));
    assert!(document.scroll_by(0.0, 25.0));
    assert!(document.scroll().1 > 0.0);
    let scrolled = document.frame(160, 120).expect("scrolled cached frame");
    assert!(Arc::ptr_eq(first_pixels, &scrolled.images()[0].data));
    let mut parent = LiveryPaintList::new(paint_list_api::DeviceIntSize::new(160, 120), 1);
    let absorbed = parent.absorb_frame_commands(&first);
    assert!(!absorbed.is_empty());
    assert!(Arc::ptr_eq(first_pixels, &parent.images()[0].data));
    document.replace_image_resources([("shared.png".into(), png)]);
    let unchanged = document.frame(160, 120).expect("unchanged resource frame");
    assert!(Arc::ptr_eq(first_pixels, &unchanged.images()[0].data));

    let red = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]));
    let mut replacement = Vec::new();
    red.write_to(
        &mut std::io::Cursor::new(&mut replacement),
        image::ImageFormat::Png,
    )
    .expect("encode replacement");
    document.replace_image_resources([("shared.png".into(), replacement)]);
    let changed = document.frame(160, 120).expect("replacement frame");
    assert_eq!(
        (changed.images()[0].width, changed.images()[0].height),
        (1, 1)
    );
    assert!(!Arc::ptr_eq(first_pixels, &changed.images()[0].data));

    document.replace_image_resources(std::iter::empty());
    let removed = document.frame(160, 120).expect("removed resource frame");
    assert!(removed.images().is_empty());
}

#[cfg(feature = "image-decode")]
#[test]
fn retained_data_url_layout_and_paint_use_one_cached_raster() {
    use crate::ImageSourceLookup as _;
    use base64::Engine as _;
    use std::sync::Arc;

    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode data image");
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    let dom = ScriptedDom::from_serialized_document(&format!(
        "<html><body><img src='{url}'></body></html>"
    ));
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["body { margin: 0; }"]),
        Device::screen(160.0, 120.0),
    );
    let list = document.frame(160, 120).expect("data image frame");
    let cached = document
        .image_sources
        .decoded(&url)
        .expect("cached data image");
    assert_eq!((cached.width, cached.height), (2, 3));
    assert!(Arc::ptr_eq(&list.images()[0].data, &cached.data));
    let next = document.frame(160, 120).expect("cached frame");
    assert!(Arc::ptr_eq(&list.images()[0].data, &next.images()[0].data));
}

#[cfg(feature = "image-decode")]
#[test]
fn changing_background_data_urls_retires_old_pixels_but_keeps_hidden_img() {
    use crate::ImageSourceLookup as _;
    use base64::Engine as _;
    use std::sync::Arc;

    let data_url = |color: [u8; 4]| {
        let image = image::RgbaImage::from_pixel(2, 3, image::Rgba(color));
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode data image");
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    };
    let hidden_url = data_url([0, 0, 255, 255]);
    let first_background = data_url([255, 0, 0, 255]);
    let html = format!(
        "<html><body><img src='{hidden_url}' style='visibility:hidden'><div id=bg style=\"width:20px;height:20px;background-image:url({first_background})\"></div></body></html>"
    );
    let mut document = LiveryDocument::new(
        ScriptedDom::from_serialized_document(&html),
        StyleSet::cambium(&["body { margin: 0; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial image frame");
    let hidden_pixels = document
        .image_sources
        .decoded(&hidden_url)
        .expect("hidden image cached");
    let background = by_id(document.dom(), "bg");
    for color in [[0, 255, 0, 255], [255, 255, 0, 255], [0, 255, 255, 255]] {
        let url = data_url(color);
        let style = format!("width:20px;height:20px;background-image:url({url})");
        document.mutate_dom(|dom| dom.set_attribute(background, attr("style"), &style));
        let list = document.frame(160, 120).expect("changed background frame");
        assert_eq!(document.image_sources.cached_data_url_count(), 2);
        assert!(
            list.commands()
                .iter()
                .filter_map(|command| match command {
                    paint_list_api::PaintCmd::DrawImage(image) => list
                        .images()
                        .iter()
                        .find(|resource| resource.key == image.image_key),
                    _ => None,
                })
                .any(|resource| resource.data.starts_with(&color)),
            "current background paints decoded pixels"
        );
        let retained_hidden = document
            .image_sources
            .decoded(&hidden_url)
            .expect("active hidden image");
        assert!(Arc::ptr_eq(&hidden_pixels.data, &retained_hidden.data));
    }
    document
        .mutate_dom(|dom| dom.set_attribute(background, attr("style"), "width:20px;height:20px"));
    document.frame(160, 120).expect("background removed frame");
    assert_eq!(document.image_sources.cached_data_url_count(), 1);
}

#[cfg(feature = "image-decode")]
#[test]
fn retained_root_img_src_changes_retire_prior_data_urls() {
    use base64::Engine as _;

    let data_url = |color: [u8; 4]| {
        let image = image::RgbaImage::from_pixel(2, 3, image::Rgba(color));
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode image");
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    };
    let first_url = data_url([255, 0, 0, 255]);
    let html = format!(
        "<html><body><div id=scope><img id=target src='{first_url}'></div><div id=outside>outside</div></body></html>"
    );
    let mut dom = ScriptedDom::from_serialized_document(&html);
    dom.drain_mutations(&mut Vec::new());
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "body { margin: 0; } #scope { display: flex; width: 100px; } #outside { width: 80px; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("first image frame");
    let target = by_id(document.dom(), "target");
    let scope = by_id(document.dom(), "scope");
    for (revision, color) in [[0, 255, 0, 255], [0, 0, 255, 255]].into_iter().enumerate() {
        let url = data_url(color);
        let previous_relayout = document.retained_root_relayout_generation;
        // The empty image's own Inline context cannot be a retained root.
        // A same-batch inert ancestor change selects the supported Flex root.
        document.mutate_dom(|dom| {
            dom.set_attribute(target, attr("src"), &url);
            dom.set_attribute(scope, attr("data-revision"), &revision.to_string());
        });
        assert_eq!(
            document.last_layout_damage(),
            Some(&LayoutDamage {
                kind: LayoutDamageKind::Dom,
                roots: vec![scope],
                full_document: false,
            })
        );
        let list = document
            .frame(160, 120)
            .expect("retained image replacement");
        assert_eq!(
            document.retained_root_relayout_generation,
            previous_relayout + 1,
            "src replacement uses retained-root formatting"
        );
        assert_eq!(document.image_sources.cached_data_url_count(), 1);
        assert!(
            list.images()
                .iter()
                .any(|resource| resource.data.starts_with(&color))
        );
    }
}

fn attr(name: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(name))
}

fn by_id(dom: &ScriptedDom, id: &str) -> NodeId {
    find_id(dom, dom.document(), id).expect("fixture node")
}

/// Resolve every CSS generic family to Ahem, so geometry that depends on a
/// document's default or generic text does not vary with the host platform's
/// font mapping. Ahem's content area is exactly one em.
fn bind_ahem_generics(document: &mut LiveryDocument<ScriptedDom>) {
    let ahem = include_bytes!("../../../../tests/wpt/tests/fonts/Ahem.ttf");
    document
        .replace_generic_font_resources(
            ["serif", "sans-serif", "monospace", "system-ui"]
                .map(|generic| (generic.to_owned(), ahem.to_vec())),
        )
        .expect("Ahem binds to every generic family");
}

fn generated_ids(
    document: &LiveryDocument<ScriptedDom>,
    node: NodeId,
) -> Vec<(buckram::BoxId, Vec<buckram::FragmentId>)> {
    let layout = document.layout.as_ref().expect("completed frame");
    layout
        .fragments
        .boxes()
        .boxes_for_node(node)
        .iter()
        .copied()
        .map(|box_id| {
            (
                box_id,
                layout
                    .fragments
                    .fragments()
                    .fragment_ids_for_box(box_id)
                    .to_vec(),
            )
        })
        .collect()
}

fn assert_table_paint_sources_are_live(document: &LiveryDocument<ScriptedDom>, node: NodeId) {
    let layout = document.layout.as_ref().expect("completed frame");
    let paint = layout
        .fragments
        .table_paint_for_node(node)
        .expect("retained table paint model");
    for source in paint
        .fragments()
        .iter()
        .filter_map(|fragment| fragment.box_id)
    {
        assert!(
            !layout
                .fragments
                .fragments()
                .fragment_ids_for_box(source)
                .is_empty(),
            "each retained table paint source names a live reconciled box",
        );
    }
}

fn table_wrapper_fragment_id(
    document: &LiveryDocument<ScriptedDom>,
    node: NodeId,
) -> buckram::FragmentId {
    let layout = document.layout.as_ref().expect("completed frame");
    let grid = layout
        .fragments
        .boxes()
        .principal_box(node)
        .expect("table grid box");
    let wrapper = layout.fragments.boxes()[grid]
        .parent()
        .expect("table wrapper box");
    assert_eq!(
        layout.fragments.boxes()[wrapper].display.internal_table,
        Some(buckram::InternalTableRole::Wrapper),
    );
    match layout.fragments.fragments().fragment_ids_for_box(wrapper) {
        [fragment] => *fragment,
        fragments => panic!("one table wrapper fragment, got {fragments:?}"),
    }
}

#[test]
fn retained_text_position_query_is_frame_backed_and_selection_free() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=target>retained geometry</div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; } #target { width: 120px; height: 24px; }"]),
        Device::screen(160.0, 120.0),
    );
    let target = by_id(document.dom(), "target");
    let source = document
        .dom()
        .dom_children(target)
        .find(|node| document.dom().kind(*node) == NodeKind::Text)
        .expect("target text source");

    assert!(document.text_position_at_point(0.0, 0.0).is_none());
    document.frame(160, 120).expect("retained frame");
    let caret = document.caret_rect(source, 0).expect("retained caret");
    assert_eq!(
        document.text_position_at_point(caret.x, caret.y + caret.height * 0.5),
        Some((source, 0))
    );
    assert!(document.text_selection().is_none());
}

#[test]
fn retained_layout_borrows_the_completed_frame_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=target>retained geometry</div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; } #target { width: 120px; height: 24px; }"]),
        Device::screen(160.0, 120.0),
    );

    assert!(document.retained_layout().is_none());
    document.frame(160, 120).expect("completed frame");
    let target = by_id(document.dom(), "target");
    let completed_generation = document.layout_generation();

    assert!(
        document
            .retained_layout()
            .is_some_and(|layout| layout.get(target).is_some())
    );
    assert_eq!(document.layout_generation(), completed_generation);
}

#[test]
fn retained_relayout_keeps_unrelated_and_table_generated_ids_after_sibling_insertion() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body id=body><div id=changed>changed</div><table id=table><tbody><tr><td>cell</td></tr></tbody></table><div id=outside>outside</div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "body { margin: 0; } table { display: table; border-spacing: 0; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 40px; height: 20px; }",
        ]),
        Device::screen(240.0, 160.0),
    );
    document.frame(240, 160).expect("initial frame");
    let table = by_id(document.dom(), "table");
    let outside = by_id(document.dom(), "outside");
    let table_before = generated_ids(&document, table);
    let outside_before = generated_ids(&document, outside);
    assert_table_paint_sources_are_live(&document, table);
    assert!(
        table_before.len() >= 2,
        "the table receipt includes its retained wrapper and grid boxes",
    );

    document.mutate_dom(|dom| {
        let body = by_id(dom, "body");
        let changed = by_id(dom, "changed");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        let text = dom.create_text("inserted");
        dom.append_child(inserted, text);
        dom.insert_before(body, inserted, Some(changed));
    });
    document.frame(240, 160).expect("inserted-sibling frame");

    assert_eq!(generated_ids(&document, table), table_before);
    assert_eq!(generated_ids(&document, outside), outside_before);
    assert_table_paint_sources_are_live(&document, table);
    assert!(
        !generated_ids(&document, by_id(document.dom(), "inserted")).is_empty(),
        "the inserted sibling receives separate live identities",
    );
}

#[test]
fn retained_mutation_paints_like_a_fresh_final_document() {
    let initial =
        "<html><body id=body><div id=before>before</div><div id=after>after</div></body></html>";
    let final_document = "<html><body id=body><div id=before>before</div><div id=inserted>inserted</div><div id=after>after</div></body></html>";
    let styles = || {
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } div { width: 100px; height: 20px; } \
             #inserted { background: blue; }",
        ])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(160.0, 120.0));
    retained.frame(160, 120).expect("initial retained frame");

    retained.mutate_dom(|dom| {
        let body = by_id(dom, "body");
        let after = by_id(dom, "after");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        let text = dom.create_text("inserted");
        dom.append_child(inserted, text);
        dom.insert_before(body, inserted, Some(after));
    });
    let retained_paint = retained.frame(160, 120).expect("retained final frame");

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(160.0, 120.0));
    let fresh_paint = fresh.frame(160, 120).expect("fresh final frame");

    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "retained mutation and fresh final-document layout must emit the same paint commands",
    );
    assert_eq!(
        retained.content_height(0),
        fresh.content_height(0),
        "the same final DOM has the same retained document extent",
    );
}

#[test]
fn dom_mutation_records_its_nearest_formatting_context_root() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=flex><div id=existing>existing</div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #flex { display: flex; width: 120px; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    let flex = by_id(document.dom(), "flex");

    document.mutate_dom(|dom| {
        let flex = by_id(dom, "flex");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.append_child(flex, inserted);
    });

    assert_eq!(
        document.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![flex],
            full_document: false,
        }),
        "K5h records the flex root whose child list changed",
    );
}

#[test]
fn retained_formatting_root_splice_refreshes_descendants_and_keeps_outside_identity() {
    let initial = "<html><body><div id=flex><div id=child>child</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=flex style=\"width: 180px\"><div id=child>child</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #flex { display: flex; width: 100px; height: 40px; background: red; } \
             #child { width: 40px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let flex = by_id(retained.dom(), "flex");
    let child = by_id(retained.dom(), "child");
    let outside = by_id(retained.dom(), "outside");
    let flex_before = generated_ids(&retained, flex);
    let child_before = generated_ids(&retained, child);
    let outside_before = generated_ids(&retained, outside);
    let layout_generation = retained.layout_generation();

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "flex"), attr("style"), "width: 180px");
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![flex],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 120).expect("spliced retained frame");

    assert_eq!(retained.layout_generation(), layout_generation + 1);
    assert_eq!(generated_ids(&retained, flex), flex_before);
    assert_ne!(
        generated_ids(&retained, child),
        child_before,
        "the selected formatting root receives fresh descendant fragments"
    );
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(
        retained.identity_source.is_none() && !retained.layout_dirty,
        "the selected root was published into the retained layout"
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the spliced root must paint like a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_flex_root_splice_accepts_an_inserted_child_box() {
    let initial = "<html><body><div id=flex><div id=existing>existing</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=flex><div id=existing>existing</div><div id=inserted>inserted</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #flex { display: flex; width: 180px; height: 40px; background: red; } \
             #existing, #inserted { width: 60px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let flex = by_id(retained.dom(), "flex");
    let existing = by_id(retained.dom(), "existing");
    let outside = by_id(retained.dom(), "outside");
    let flex_before = generated_ids(&retained, flex);
    let existing_before = generated_ids(&retained, existing);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let flex = by_id(dom, "flex");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        let text = dom.create_text("inserted");
        dom.append_child(inserted, text);
        dom.append_child(flex, inserted);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![flex],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 120).expect("spliced retained frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the text-bearing flex root takes the selected-root formatter",
    );
    assert_eq!(generated_ids(&retained, flex), flex_before);
    assert_ne!(generated_ids(&retained, existing), existing_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(
        !generated_ids(&retained, by_id(retained.dom(), "inserted")).is_empty(),
        "the new child is published through the fresh selected-root box tree",
    );
    assert!(retained.text_target("existing").is_some());
    assert!(retained.text_target("inserted").is_some());
    assert!(retained.text_target("outside").is_some());

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the selected flex-root splice must paint like a fresh structural mutation",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_grid_root_splice_accepts_an_inserted_child_box() {
    let initial = "<html><body><div id=grid><div id=existing>existing</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=grid><div id=existing>existing</div><div id=inserted>inserted</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #grid { display: grid; grid-template-columns: 60px 60px; width: 180px; height: 40px; background: red; } \
             #existing, #inserted { width: 60px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let grid = by_id(retained.dom(), "grid");
    let existing = by_id(retained.dom(), "existing");
    let outside = by_id(retained.dom(), "outside");
    let grid_before = generated_ids(&retained, grid);
    let existing_before = generated_ids(&retained, existing);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let grid = by_id(dom, "grid");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        let text = dom.create_text("inserted");
        dom.append_child(inserted, text);
        dom.append_child(grid, inserted);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![grid],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 120).expect("spliced retained frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the text-bearing grid root takes the selected-root formatter",
    );
    assert_eq!(generated_ids(&retained, grid), grid_before);
    assert_ne!(generated_ids(&retained, existing), existing_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(
        !generated_ids(&retained, by_id(retained.dom(), "inserted")).is_empty(),
        "the new child is published through the fresh selected-root box tree",
    );
    assert!(retained.text_target("existing").is_some());
    assert!(retained.text_target("inserted").is_some());
    assert!(retained.text_target("outside").is_some());

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the selected grid-root splice must paint like a fresh structural mutation",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_adds_its_first_text_source_in_dom_order() {
    let initial = "<html><body><div id=flex><div id=existing></div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=flex><div id=existing></div><div id=inserted>inside</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #flex { display: flex; width: 180px; height: 40px; background: red; } \
             #existing, #inserted { width: 60px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let flex = by_id(retained.dom(), "flex");
    let existing = by_id(retained.dom(), "existing");
    let outside = by_id(retained.dom(), "outside");
    let flex_before = generated_ids(&retained, flex);
    let existing_before = generated_ids(&retained, existing);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let flex = by_id(dom, "flex");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        let text = dom.create_text("inside");
        dom.append_child(inserted, text);
        dom.append_child(flex, inserted);
    });
    let retained_paint = retained.frame(240, 120).expect("locally formatted frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the first text source takes the selected-root formatter instead of the complete-layout publication path",
    );
    assert_eq!(generated_ids(&retained, flex), flex_before);
    assert_ne!(generated_ids(&retained, existing), existing_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(
        !generated_ids(&retained, by_id(retained.dom(), "inserted")).is_empty(),
        "the selected-root formatter publishes the inserted descendant",
    );
    assert!(retained.text_target("inside").is_some());
    assert!(retained.text_target("outside").is_some());
    let inserted_text = retained
        .dom()
        .dom_children(by_id(retained.dom(), "inserted"))
        .find(|node| retained.dom().kind(*node) == NodeKind::Text)
        .expect("inserted text source");
    let outside_text = retained
        .dom()
        .dom_children(by_id(retained.dom(), "outside"))
        .find(|node| retained.dom().kind(*node) == NodeKind::Text)
        .expect("outside text source");
    let text_order = retained
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.text_frame())
        .expect("retained text frame")
        .text_order();
    let inserted_index = text_order
        .iter()
        .position(|source| *source == inserted_text)
        .expect("inserted source stays ordered");
    let outside_index = text_order
        .iter()
        .position(|source| *source == outside_text)
        .expect("outside source stays ordered");
    assert!(inserted_index < outside_index);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the locally formatted flex root paints like a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_reflows_a_text_free_grid_subtree() {
    let initial = "<html><body><div id=grid><div id=existing></div></div><div id=outside></div></body></html>";
    let final_document = "<html><body><div id=grid><div id=existing></div><div id=inserted></div></div><div id=outside></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #grid { display: grid; grid-template-columns: 60px 60px; width: 180px; height: 40px; background: red; } \
             #existing, #inserted { width: 60px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let grid = by_id(retained.dom(), "grid");
    let existing = by_id(retained.dom(), "existing");
    let outside = by_id(retained.dom(), "outside");
    let grid_before = generated_ids(&retained, grid);
    let existing_before = generated_ids(&retained, existing);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let grid = by_id(dom, "grid");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        dom.append_child(grid, inserted);
    });
    let retained_paint = retained.frame(240, 120).expect("locally formatted frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the text-free grid mutation takes the selected-root formatter instead of the complete-layout publication path",
    );
    assert_eq!(generated_ids(&retained, grid), grid_before);
    assert_ne!(generated_ids(&retained, existing), existing_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(
        !generated_ids(&retained, by_id(retained.dom(), "inserted")).is_empty(),
        "the selected-root formatter publishes the inserted descendant",
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the locally formatted grid root paints like a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_drops_retired_text_sources() {
    let initial = "<html><body><div id=flex><div id=removed>remove me</div><div id=survives>survives</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=flex><div id=survives>survives</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #flex { display: flex; width: 180px; height: 40px; background: red; } \
             #removed, #survives { width: 60px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let flex = by_id(retained.dom(), "flex");
    let survives = by_id(retained.dom(), "survives");
    let outside = by_id(retained.dom(), "outside");
    let flex_before = generated_ids(&retained, flex);
    let survives_before = generated_ids(&retained, survives);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| dom.remove_child(by_id(dom, "removed")));
    let retained_paint = retained.frame(240, 120).expect("locally formatted frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "removing text takes the selected-root formatter",
    );
    assert_eq!(generated_ids(&retained, flex), flex_before);
    assert_ne!(generated_ids(&retained, survives), survives_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(retained.text_target("remove me").is_none());
    assert!(retained.text_target("survives").is_some());
    assert!(retained.text_target("outside").is_some());

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the retained frame drops text whose selected subtree retired",
    );
    assert_eq!(
        format!("{:?}", retained_paint.fonts()),
        format!("{:?}", fresh_paint.fonts()),
        "retired text cannot retain a font resource in the paint list",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_updates_fixed_root_overflow() {
    let initial = "<html><body><div id=flex><div id=existing></div></div><div id=outside></div></body></html>";
    let final_document = "<html><body><div id=flex><div id=existing></div><div id=inserted></div></div><div id=outside></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #flex { display: flex; flex-direction: column; width: 100px; height: 40px; background: red; } \
             #existing { flex-shrink: 0; width: 100px; height: 20px; background: blue; } \
             #inserted { flex-shrink: 0; width: 100px; height: 100px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(160.0, 120.0));
    retained.frame(160, 120).expect("initial retained frame");
    let flex = by_id(retained.dom(), "flex");
    let outside = by_id(retained.dom(), "outside");
    let flex_before = generated_ids(&retained, flex);
    let outside_before = generated_ids(&retained, outside);
    let content_height = retained.content_height(0);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let flex = by_id(dom, "flex");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        dom.append_child(flex, inserted);
    });
    let retained_paint = retained.frame(160, 120).expect("locally formatted frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "fixed-size overflow takes the selected-root formatter",
    );
    assert_eq!(generated_ids(&retained, flex), flex_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert!(retained.content_height(0) > content_height);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(160.0, 120.0));
    let fresh_paint = fresh.frame(160, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "overflow from the locally formatted root paints like a fresh document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_promotes_a_changed_size_to_its_block_parent() {
    let initial = "<html><body><div id=host><div id=flex><div id=existing></div></div><div id=after></div></div><div id=outside></div></body></html>";
    let final_document = "<html><body><div id=host><div id=flex><div id=existing></div><div id=inserted></div></div><div id=after></div></div><div id=outside></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #host { width: 160px; height: 120px; background: red; } \
             #flex { display: flex; flex-direction: column; width: 100px; background: blue; } \
             #existing { flex-shrink: 0; width: 100px; height: 20px; } \
             #inserted { flex-shrink: 0; width: 100px; height: 60px; } \
             #after { width: 100px; height: 20px; background: yellow; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 180.0));
    retained.frame(240, 180).expect("initial retained frame");
    let host = by_id(retained.dom(), "host");
    let flex = by_id(retained.dom(), "flex");
    let after = by_id(retained.dom(), "after");
    let outside = by_id(retained.dom(), "outside");
    let host_before = generated_ids(&retained, host);
    let flex_before = generated_ids(&retained, flex);
    let after_before = generated_ids(&retained, after);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let flex = by_id(dom, "flex");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        dom.append_child(flex, inserted);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![flex],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 180).expect("promoted retained frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "a changed flex used size promotes to its block formatting parent",
    );
    assert_eq!(generated_ids(&retained, host), host_before);
    assert_ne!(generated_ids(&retained, flex), flex_before);
    assert_ne!(generated_ids(&retained, after), after_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 180.0));
    let fresh_paint = fresh.frame(240, 180).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the promoted block root paints like a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_promotes_through_a_changed_parent_to_a_stable_ancestor() {
    let initial = "<html><body><div id=host><div id=parent><div id=flex><div id=existing></div></div><div id=after></div></div></div><div id=outside></div></body></html>";
    let final_document = "<html><body><div id=host><div id=parent><div id=flex><div id=existing></div><div id=inserted></div></div><div id=after></div></div></div><div id=outside></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #host { width: 160px; height: 160px; background: red; } \
             #parent { width: 160px; background: orange; } \
             #flex { display: flex; flex-direction: column; width: 100px; background: blue; } \
             #existing { flex-shrink: 0; width: 100px; height: 20px; } \
             #inserted { flex-shrink: 0; width: 100px; height: 60px; } \
             #after { width: 100px; height: 20px; background: yellow; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 220.0));
    retained.frame(240, 220).expect("initial retained frame");
    let host = by_id(retained.dom(), "host");
    let parent = by_id(retained.dom(), "parent");
    let flex = by_id(retained.dom(), "flex");
    let after = by_id(retained.dom(), "after");
    let outside = by_id(retained.dom(), "outside");
    let host_before = generated_ids(&retained, host);
    let parent_before = generated_ids(&retained, parent);
    let flex_before = generated_ids(&retained, flex);
    let after_before = generated_ids(&retained, after);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let flex = by_id(dom, "flex");
        let inserted = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("div"),
        ));
        dom.set_attribute(inserted, attr("id"), "inserted");
        dom.append_child(flex, inserted);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![flex],
            full_document: false,
        })
    );
    let retained_paint = retained
        .frame(240, 220)
        .expect("ancestor-promoted retained frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the formatter promotes only after each selected root grows",
    );
    assert_eq!(generated_ids(&retained, host), host_before);
    assert_ne!(generated_ids(&retained, parent), parent_before);
    assert_ne!(generated_ids(&retained, flex), flex_before);
    assert_ne!(generated_ids(&retained, after), after_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 220.0));
    let fresh_paint = fresh.frame(240, 220).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the stable ancestor paints like a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_formatter_replaces_a_fixed_size_table_and_its_paint_plane() {
    let initial = "<html><body><table id=table><tbody><tr id=row><td id=first></td></tr></tbody></table><div id=outside></div></body></html>";
    let final_document = "<html><body><table id=table><tbody><tr id=row><td id=first></td><td id=second></td></tr></tbody></table><div id=outside></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             table { display: table; table-layout: fixed; width: 120px; height: 80px; border-spacing: 0; background: blue; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 40px; height: 20px; background: yellow; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 180.0));
    retained.frame(240, 180).expect("initial retained frame");
    let table = by_id(retained.dom(), "table");
    let row = by_id(retained.dom(), "row");
    let first = by_id(retained.dom(), "first");
    let outside = by_id(retained.dom(), "outside");
    let wrapper_before = table_wrapper_fragment_id(&retained, table);
    let table_before = generated_ids(&retained, table);
    let first_before = generated_ids(&retained, first);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;
    assert_table_paint_sources_are_live(&retained, table);

    retained.mutate_dom(|dom| {
        let row = by_id(dom, "row");
        let cell = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("td"),
        ));
        dom.set_attribute(cell, attr("id"), "second");
        dom.append_child(row, cell);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![row],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 180).expect("retained table frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the fixed-size table uses the selected-root formatter",
    );
    assert_eq!(table_wrapper_fragment_id(&retained, table), wrapper_before);
    assert_ne!(generated_ids(&retained, table), table_before);
    assert_ne!(generated_ids(&retained, first), first_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);
    assert_table_paint_sources_are_live(&retained, table);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 180.0));
    let fresh_paint = fresh.frame(240, 180).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the retained table paint plane matches a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_nested_auto_table_remeasures_outer_columns_like_fresh_layout() {
    let html = |inner_text: &str| {
        format!(
            "<html><body><div id=host><span id=outer>\
             <span class=row><span id=c1 class=cell>Row 1, Col 1</span>\
             <span id=c2 class=cell>Row 1, Col 2</span>\
             <span id=inner>{inner_text}</span></span>\
             <span class=row><span class=cell>Row 22, Col 1</span>\
             <span class=cell>Row 22, Col 2</span>\
             <span class=cell>Row 22, Col 3</span></span>\
             </span></div></body></html>"
        )
    };
    let styles = || {
        StyleSet::cambium(&["html, body { margin:0; font:16px monospace; } \
             #host { width:600px; } #outer { display:table; width:600px; border-spacing:0; } \
             .row { display:table-row; } .cell { display:table-cell; } \
             #inner { display:table; border-spacing:0; }"])
    };
    let geometry = |document: &LiveryDocument<ScriptedDom>| {
        let layout = document.layout.as_ref().expect("completed table frame");
        ["c1", "c2", "inner"].map(|id| {
            layout
                .fragments
                .get(by_id(document.dom(), id))
                .unwrap_or_else(|| panic!("fragment for #{id}"))
                .physical_rect()
        })
    };
    let mut dom = ScriptedDom::from_serialized_document(&html("short label"));
    dom.drain_mutations(&mut Vec::new());
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(640.0, 240.0));
    bind_ahem_generics(&mut retained);
    retained.frame(640, 240).expect("initial retained frame");
    let initial = geometry(&retained);

    let final_text = "word ".repeat(40);
    retained.mutate_dom(|dom| {
        let inner = by_id(dom, "inner");
        let text = dom.dom_children(inner).next().expect("inner table text");
        dom.set_text(text, &final_text);
    });
    retained.frame(640, 240).expect("mutated retained frame");
    let changed = geometry(&retained);
    assert!(changed[2].width > initial[2].width + 10.0);
    assert!(
        changed[2].width <= 600.5,
        "inner table keeps its used width"
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(&html(&final_text));
    fresh_dom.drain_mutations(&mut Vec::new());
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(640.0, 240.0));
    bind_ahem_generics(&mut fresh);
    fresh.frame(640, 240).expect("fresh final frame");
    let expected = geometry(&fresh);
    for (index, id) in ["c1", "c2", "inner"].into_iter().enumerate() {
        let retained_rect = changed[index];
        let fresh_rect = expected[index];
        assert_near(retained_rect.x, fresh_rect.x, &format!("#{id} x"));
        assert_near(
            retained_rect.width,
            fresh_rect.width,
            &format!("#{id} width"),
        );
    }
    retained.frame(640, 240).expect("cached retained frame");
    assert_eq!(geometry(&retained), changed);
}

#[test]
fn retained_root_formatter_replaces_a_captioned_fixed_size_table() {
    let initial = "<html><body><table id=table><caption id=caption>caption</caption><tbody><tr id=row><td id=first></td></tr></tbody></table><div id=outside></div></body></html>";
    let final_document = "<html><body><table id=table><caption id=caption>caption</caption><tbody><tr id=row><td id=first></td><td id=second></td></tr></tbody></table><div id=outside></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             table { display: table; table-layout: fixed; width: 120px; height: 80px; border-spacing: 0; background: blue; } \
             caption { display: table-caption; width: 120px; height: 20px; background: red; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 40px; height: 20px; background: yellow; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 200.0));
    retained.frame(240, 200).expect("initial retained frame");
    let table = by_id(retained.dom(), "table");
    let row = by_id(retained.dom(), "row");
    let caption = by_id(retained.dom(), "caption");
    let outside = by_id(retained.dom(), "outside");
    let wrapper_before = table_wrapper_fragment_id(&retained, table);
    let caption_before = generated_ids(&retained, caption);
    let outside_before = generated_ids(&retained, outside);
    let local_generation = retained.retained_root_relayout_generation;

    retained.mutate_dom(|dom| {
        let row = by_id(dom, "row");
        let cell = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("td"),
        ));
        dom.set_attribute(cell, attr("id"), "second");
        dom.append_child(row, cell);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![row],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 200).expect("retained table frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "a stable table wrapper admits its caption and grid together",
    );
    assert_eq!(table_wrapper_fragment_id(&retained, table), wrapper_before);
    assert_ne!(generated_ids(&retained, caption), caption_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 200.0));
    let fresh_paint = fresh.frame(240, 200).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the captioned table paints like a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_table_root_keeps_an_unrelated_table_paint_plane_live() {
    let initial = "<html><body><table id=changed><tbody><tr id=row><td id=first></td></tr></tbody></table><table id=other><tbody><tr><td id=other-cell></td></tr></tbody></table></body></html>";
    let final_document = "<html><body><table id=changed><tbody><tr id=row><td id=first></td><td id=second></td></tr></tbody></table><table id=other><tbody><tr><td id=other-cell></td></tr></tbody></table></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             table { display: table; table-layout: fixed; width: 120px; height: 80px; border-spacing: 0; background: blue; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 40px; height: 20px; background: yellow; } \
             #other-cell { position: absolute; top: 0; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 220.0));
    retained.frame(240, 220).expect("initial retained frame");
    let changed = by_id(retained.dom(), "changed");
    let row = by_id(retained.dom(), "row");
    let other = by_id(retained.dom(), "other");
    let changed_wrapper_before = table_wrapper_fragment_id(&retained, changed);
    let other_wrapper_before = table_wrapper_fragment_id(&retained, other);
    let other_before = generated_ids(&retained, other);
    let local_generation = retained.retained_root_relayout_generation;
    assert_table_paint_sources_are_live(&retained, changed);
    assert_table_paint_sources_are_live(&retained, other);
    let initial_ledger = retained
        .table_shadow_ledger()
        .expect("completed table ledger");
    assert_eq!(
        initial_ledger.assigned, 2,
        "one contribution per live table"
    );
    assert_eq!(
        initial_ledger.honored, 1,
        "the zero-contribution table has no cell track to verify",
    );
    assert!(
        initial_ledger.positioning_gaps.is_empty(),
        "the untouched table's absolute cell has a shared K5 route",
    );

    retained.mutate_dom(|dom| {
        let row = by_id(dom, "row");
        let cell = dom.create_element(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from("td"),
        ));
        dom.set_attribute(cell, attr("id"), "second");
        dom.append_child(row, cell);
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![row],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 220).expect("retained table frame");

    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "one canonical table contribution can be replaced in place",
    );
    assert_eq!(
        table_wrapper_fragment_id(&retained, changed),
        changed_wrapper_before,
    );
    assert_eq!(
        table_wrapper_fragment_id(&retained, other),
        other_wrapper_before
    );
    assert_eq!(generated_ids(&retained, other), other_before);
    assert_table_paint_sources_are_live(&retained, changed);
    assert_table_paint_sources_are_live(&retained, other);
    let retained_ledger = retained
        .table_shadow_ledger()
        .expect("retained table ledger");
    assert_eq!(
        retained_ledger.assigned, 2,
        "aggregate keeps both table entries"
    );
    assert_eq!(
        retained_ledger.honored, 1,
        "the untouched zero-contribution table has no cell track to verify",
    );
    assert!(
        retained_ledger.positioning_gaps.is_empty(),
        "the untouched table keeps its shared K5 positioning route",
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 220.0));
    let fresh_paint = fresh.frame(240, 220).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "both retained table paint planes match a fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn sticky_table_cell_uses_its_nested_scrollport_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><table id=table><tbody><tr><td id=sticky>sticky</td></tr><tr><td id=tail></td></tr></tbody></table></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } \
             table { display: table; table-layout: fixed; width: 100px; border-spacing: 0; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 100px; } \
             #sticky { position: sticky; top: 0; height: 20px; background: red; } \
             #tail { height: 180px; background: blue; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial table frame");
    let scroller = by_id(document.dom(), "scroller");
    let table = by_id(document.dom(), "table");
    let sticky = by_id(document.dom(), "sticky");
    let ids_before = generated_ids(&document, sticky);
    let table_wrapper_before = table_wrapper_fragment_id(&document, table);
    let static_rect = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(sticky))
        .map(|fragment| fragment.physical_rect())
        .expect("static table cell fragment");
    assert_eq!(static_rect.y, 120.0);
    assert!(
        !document
            .table_shadow_ledger()
            .expect("table ledger")
            .positioning_gaps
            .iter()
            .any(|record| record.gap == crate::table_shadow::TablePositioningGap::Sticky),
        "table-cell sticky uses the shared retained sticky solver",
    );

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    assert_eq!(
        document.element_scroll().get(&scroller),
        Some(&(0.0, 150.0))
    );
    document.frame(160, 120).expect("scrolled table frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let sticky_rect = active
        .get(sticky)
        .map(|fragment| fragment.physical_rect())
        .expect("active table cell fragment");
    assert_eq!(sticky_rect.y, 150.0);
    assert_eq!(sticky_rect.y - document.element_scroll()[&scroller].1, 0.0);
    assert_eq!(generated_ids(&document, sticky), ids_before);
    assert_eq!(
        table_wrapper_fragment_id(&document, table),
        table_wrapper_before
    );
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(sticky))
            .map(|fragment| fragment.physical_rect()),
        Some(static_rect),
        "scrolling keeps the retained table base layout unchanged",
    );
}

#[test]
fn sticky_table_row_moves_its_cell_subtree_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><table id=table><tbody><tr id=sticky-row><td id=sticky-cell>sticky</td></tr><tr><td id=tail-cell></td></tr></tbody></table></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } \
             table { display: table; table-layout: fixed; width: 100px; border-spacing: 0; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 100px; } \
             #sticky-row { position: sticky; top: 0; height: 20px; background: red; } \
             #tail-cell { height: 180px; background: blue; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial table frame");
    let scroller = by_id(document.dom(), "scroller");
    let table = by_id(document.dom(), "table");
    let sticky_row = by_id(document.dom(), "sticky-row");
    let sticky_cell = by_id(document.dom(), "sticky-cell");
    let row_ids_before = generated_ids(&document, sticky_row);
    let cell_ids_before = generated_ids(&document, sticky_cell);
    let table_wrapper_before = table_wrapper_fragment_id(&document, table);
    let static_row = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(sticky_row))
        .map(|fragment| fragment.physical_rect())
        .expect("static table row fragment");
    assert_eq!(static_row.y, 120.0);
    assert!(
        !document
            .table_shadow_ledger()
            .expect("table ledger")
            .positioning_gaps
            .iter()
            .any(|record| record.gap == crate::table_shadow::TablePositioningGap::Sticky),
        "row sticky uses the shared retained sticky solver",
    );

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    document.frame(160, 120).expect("scrolled table frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let row_rect = active
        .get(sticky_row)
        .map(|fragment| fragment.physical_rect())
        .expect("active table row fragment");
    let cell_rect = active
        .get(sticky_cell)
        .map(|fragment| fragment.physical_rect())
        .expect("active table cell fragment");
    assert_eq!(row_rect.y, 150.0);
    assert_eq!(cell_rect.y, 150.0);
    assert_eq!(row_rect.y - document.element_scroll()[&scroller].1, 0.0);
    assert_eq!(generated_ids(&document, sticky_row), row_ids_before);
    assert_eq!(generated_ids(&document, sticky_cell), cell_ids_before);
    assert_eq!(
        table_wrapper_fragment_id(&document, table),
        table_wrapper_before
    );
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(sticky_row))
            .map(|fragment| fragment.physical_rect()),
        Some(static_row),
        "scrolling keeps the retained table row base layout unchanged",
    );
}

#[test]
fn sticky_table_row_group_moves_its_row_subtree_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><table id=table><tbody id=sticky-group><tr id=sticky-row><td id=sticky-cell>sticky</td></tr></tbody><tbody><tr><td id=tail-cell></td></tr></tbody></table></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } \
             table { display: table; table-layout: fixed; width: 100px; border-spacing: 0; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 100px; } \
             #sticky-group { position: sticky; top: 0; } \
             #sticky-row { height: 20px; background: red; } \
             #tail-cell { height: 180px; background: blue; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial table frame");
    let scroller = by_id(document.dom(), "scroller");
    let table = by_id(document.dom(), "table");
    let sticky_group = by_id(document.dom(), "sticky-group");
    let sticky_row = by_id(document.dom(), "sticky-row");
    let sticky_cell = by_id(document.dom(), "sticky-cell");
    let group_ids_before = generated_ids(&document, sticky_group);
    let row_ids_before = generated_ids(&document, sticky_row);
    let cell_ids_before = generated_ids(&document, sticky_cell);
    let table_wrapper_before = table_wrapper_fragment_id(&document, table);
    let static_group = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(sticky_group))
        .map(|fragment| fragment.physical_rect())
        .expect("static table row-group fragment");
    assert_eq!(static_group.y, 120.0);
    assert!(
        !document
            .table_shadow_ledger()
            .expect("table ledger")
            .positioning_gaps
            .iter()
            .any(|record| record.gap == crate::table_shadow::TablePositioningGap::Sticky),
        "row-group sticky uses the shared retained sticky solver",
    );

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    document.frame(160, 120).expect("scrolled table frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let group_rect = active
        .get(sticky_group)
        .map(|fragment| fragment.physical_rect())
        .expect("active table row-group fragment");
    let row_rect = active
        .get(sticky_row)
        .map(|fragment| fragment.physical_rect())
        .expect("active table row fragment");
    let cell_rect = active
        .get(sticky_cell)
        .map(|fragment| fragment.physical_rect())
        .expect("active table cell fragment");
    assert_eq!(group_rect.y, 150.0);
    assert_eq!(row_rect.y, 150.0);
    assert_eq!(cell_rect.y, 150.0);
    assert_eq!(group_rect.y - document.element_scroll()[&scroller].1, 0.0);
    assert_eq!(generated_ids(&document, sticky_group), group_ids_before);
    assert_eq!(generated_ids(&document, sticky_row), row_ids_before);
    assert_eq!(generated_ids(&document, sticky_cell), cell_ids_before);
    assert_eq!(
        table_wrapper_fragment_id(&document, table),
        table_wrapper_before
    );
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(sticky_group))
            .map(|fragment| fragment.physical_rect()),
        Some(static_group),
        "scrolling keeps the retained table row-group base layout unchanged",
    );
}

#[test]
fn sticky_table_header_group_moves_its_row_subtree_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><table id=table><thead id=sticky-group><tr id=sticky-row><td id=sticky-cell>sticky</td></tr></thead><tbody><tr><td id=tail-cell></td></tr></tbody></table></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } \
             table { display: table; table-layout: fixed; width: 100px; border-spacing: 0; } \
             thead { display: table-header-group; } tbody { display: table-row-group; } \
             tr { display: table-row; } td { display: table-cell; width: 100px; } \
             #sticky-group { position: sticky; top: 0; } \
             #sticky-row { height: 20px; background: red; } \
             #tail-cell { height: 180px; background: blue; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial table frame");
    let scroller = by_id(document.dom(), "scroller");
    let table = by_id(document.dom(), "table");
    let sticky_group = by_id(document.dom(), "sticky-group");
    let sticky_row = by_id(document.dom(), "sticky-row");
    let sticky_cell = by_id(document.dom(), "sticky-cell");
    let group_ids_before = generated_ids(&document, sticky_group);
    let row_ids_before = generated_ids(&document, sticky_row);
    let cell_ids_before = generated_ids(&document, sticky_cell);
    let table_wrapper_before = table_wrapper_fragment_id(&document, table);
    let static_group = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(sticky_group))
        .map(|fragment| fragment.physical_rect())
        .expect("static table header-group fragment");
    assert_eq!(static_group.y, 120.0);

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    document.frame(160, 120).expect("scrolled table frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let group_rect = active
        .get(sticky_group)
        .map(|fragment| fragment.physical_rect())
        .expect("active table header-group fragment");
    let row_rect = active
        .get(sticky_row)
        .map(|fragment| fragment.physical_rect())
        .expect("active table row fragment");
    let cell_rect = active
        .get(sticky_cell)
        .map(|fragment| fragment.physical_rect())
        .expect("active table cell fragment");
    assert_eq!(group_rect.y, 150.0);
    assert_eq!(row_rect.y, 150.0);
    assert_eq!(cell_rect.y, 150.0);
    assert_eq!(group_rect.y - document.element_scroll()[&scroller].1, 0.0);
    assert_eq!(generated_ids(&document, sticky_group), group_ids_before);
    assert_eq!(generated_ids(&document, sticky_row), row_ids_before);
    assert_eq!(generated_ids(&document, sticky_cell), cell_ids_before);
    assert_eq!(
        table_wrapper_fragment_id(&document, table),
        table_wrapper_before
    );
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(sticky_group))
            .map(|fragment| fragment.physical_rect()),
        Some(static_group),
        "scrolling keeps the retained header-group base layout unchanged",
    );
}

#[test]
fn sticky_table_footer_group_uses_the_scrollport_end_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><table id=table><tbody><tr><td id=tail-cell></td></tr></tbody><tfoot id=sticky-group><tr id=sticky-row><td id=sticky-cell>sticky</td></tr></tfoot></table></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } \
             table { display: table; table-layout: fixed; width: 100px; border-spacing: 0; } \
             tbody { display: table-row-group; } tfoot { display: table-footer-group; } \
             tr { display: table-row; } td { display: table-cell; width: 100px; } \
             #tail-cell { height: 180px; background: blue; } \
             #sticky-group { position: sticky; bottom: 0; } \
             #sticky-row { height: 20px; background: red; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial table frame");
    let scroller = by_id(document.dom(), "scroller");
    let table = by_id(document.dom(), "table");
    let sticky_group = by_id(document.dom(), "sticky-group");
    let sticky_row = by_id(document.dom(), "sticky-row");
    let sticky_cell = by_id(document.dom(), "sticky-cell");
    let group_ids_before = generated_ids(&document, sticky_group);
    let row_ids_before = generated_ids(&document, sticky_row);
    let cell_ids_before = generated_ids(&document, sticky_cell);
    let table_wrapper_before = table_wrapper_fragment_id(&document, table);
    let static_group = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(sticky_group))
        .map(|fragment| fragment.physical_rect())
        .expect("static table footer-group fragment");
    assert!(
        static_group.y > 120.0,
        "the footer group starts below the table's ordinary content"
    );

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    document.frame(160, 120).expect("scrolled table frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let group_rect = active
        .get(sticky_group)
        .map(|fragment| fragment.physical_rect())
        .expect("active table footer-group fragment");
    let row_rect = active
        .get(sticky_row)
        .map(|fragment| fragment.physical_rect())
        .expect("active table row fragment");
    let cell_rect = active
        .get(sticky_cell)
        .map(|fragment| fragment.physical_rect())
        .expect("active table cell fragment");
    assert_eq!(
        group_rect.y - document.element_scroll()[&scroller].1,
        80.0 - group_rect.height,
        "the footer group's subpixel height stays flush with the scrollport end",
    );
    assert_eq!(row_rect.y, group_rect.y);
    assert_eq!(cell_rect.y, group_rect.y);
    assert_eq!(generated_ids(&document, sticky_group), group_ids_before);
    assert_eq!(generated_ids(&document, sticky_row), row_ids_before);
    assert_eq!(generated_ids(&document, sticky_cell), cell_ids_before);
    assert_eq!(
        table_wrapper_fragment_id(&document, table),
        table_wrapper_before
    );
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(sticky_group))
            .map(|fragment| fragment.physical_rect()),
        Some(static_group),
        "scrolling keeps the retained footer-group base layout unchanged",
    );
}

#[test]
fn sticky_table_caption_uses_its_wrapper_scroll_extent_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><table id=table><caption id=sticky-caption>sticky</caption><tbody><tr><td id=tail-cell></td></tr></tbody></table></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } \
             table { display: table; table-layout: fixed; width: 100px; border-spacing: 0; } \
             caption { display: table-caption; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 100px; } \
             #sticky-caption { position: sticky; top: 0; height: 20px; background: red; } \
             #tail-cell { height: 180px; background: blue; }"]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial table frame");
    let scroller = by_id(document.dom(), "scroller");
    let table = by_id(document.dom(), "table");
    let caption = by_id(document.dom(), "sticky-caption");
    let caption_ids_before = generated_ids(&document, caption);
    let table_wrapper_before = table_wrapper_fragment_id(&document, table);
    let static_caption = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(caption))
        .map(|fragment| fragment.physical_rect())
        .expect("static table caption fragment");
    assert_eq!(static_caption.y, 120.0);

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    document.frame(160, 120).expect("scrolled table frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let caption_rect = active
        .get(caption)
        .map(|fragment| fragment.physical_rect())
        .expect("active table caption fragment");
    assert_eq!(caption_rect.y, 150.0);
    assert_eq!(caption_rect.y - document.element_scroll()[&scroller].1, 0.0);
    assert_eq!(generated_ids(&document, caption), caption_ids_before);
    assert_eq!(
        table_wrapper_fragment_id(&document, table),
        table_wrapper_before
    );
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(caption))
            .map(|fragment| fragment.physical_rect()),
        Some(static_caption),
        "scrolling keeps the retained caption base layout unchanged",
    );
}

#[test]
fn retained_disjoint_formatting_roots_publish_atomically() {
    let initial = "<html><body><div id=first><div id=first-child>one</div></div><div id=second><div id=second-child>two</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=first style=\"width: 160px\"><div id=first-child>one</div></div><div id=second style=\"width: 180px\"><div id=second-child>two</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #first, #second { display: flex; width: 100px; height: 30px; background: red; } \
             #first-child, #second-child { width: 40px; height: 20px; background: blue; } \
             #outside { width: 80px; height: 20px; background: green; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 160.0));
    retained.frame(240, 160).expect("initial retained frame");
    let first = by_id(retained.dom(), "first");
    let first_child = by_id(retained.dom(), "first-child");
    let second = by_id(retained.dom(), "second");
    let second_child = by_id(retained.dom(), "second-child");
    let outside = by_id(retained.dom(), "outside");
    let first_before = generated_ids(&retained, first);
    let first_child_before = generated_ids(&retained, first_child);
    let second_before = generated_ids(&retained, second);
    let second_child_before = generated_ids(&retained, second_child);
    let outside_before = generated_ids(&retained, outside);

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "first"), attr("style"), "width: 160px");
        dom.set_attribute(by_id(dom, "second"), attr("style"), "width: 180px");
    });
    assert_eq!(
        retained.last_layout_damage(),
        Some(&LayoutDamage {
            kind: LayoutDamageKind::Dom,
            roots: vec![first, second],
            full_document: false,
        })
    );
    let retained_paint = retained.frame(240, 160).expect("spliced retained frame");

    assert_eq!(generated_ids(&retained, first), first_before);
    assert_ne!(generated_ids(&retained, first_child), first_child_before);
    assert_eq!(generated_ids(&retained, second), second_before);
    assert_ne!(generated_ids(&retained, second_child), second_child_before);
    assert_eq!(generated_ids(&retained, outside), outside_before);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 160.0));
    let fresh_paint = fresh.frame(240, 160).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "every spliced root must publish as one fresh final document",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn retained_root_splice_keeps_an_unrelated_table_paint_plane_live() {
    let initial = "<html><body><div id=flex><div id=child>child</div></div><table id=table><tbody><tr><td>cell</td></tr></tbody></table></body></html>";
    let final_document = "<html><body><div id=flex style=\"width: 180px\"><div id=child>child</div></div><table id=table><tbody><tr><td>cell</td></tr></tbody></table></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #flex { display: flex; width: 100px; height: 40px; background: red; } \
             #child { width: 40px; height: 20px; background: blue; } \
             table { display: table; border-spacing: 0; background: green; } \
             tbody { display: table-row-group; } tr { display: table-row; } \
             td { display: table-cell; width: 60px; height: 20px; background: yellow; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 160.0));
    retained.frame(240, 160).expect("initial retained frame");
    let flex = by_id(retained.dom(), "flex");
    let child = by_id(retained.dom(), "child");
    let table = by_id(retained.dom(), "table");
    let flex_before = generated_ids(&retained, flex);
    let child_before = generated_ids(&retained, child);
    let table_before = generated_ids(&retained, table);
    assert_table_paint_sources_are_live(&retained, table);

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "flex"), attr("style"), "width: 180px");
    });
    let retained_paint = retained.frame(240, 160).expect("spliced retained frame");

    assert_eq!(generated_ids(&retained, flex), flex_before);
    assert_ne!(generated_ids(&retained, child), child_before);
    assert_eq!(generated_ids(&retained, table), table_before);
    assert_table_paint_sources_are_live(&retained, table);

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 160.0));
    let fresh_paint = fresh.frame(240, 160).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "fresh table paint must agree with the retained fragment tree",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn background_color_mutation_repaints_without_a_geometry_pass() {
    let initial = "<html><body><div id=target>target</div></body></html>";
    let final_document =
        "<html><body><div id=target style=\"background-color: blue\">target</div></body></html>";
    let styles = || {
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #target { width: 100px; height: 20px; }",
        ])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(160.0, 120.0));
    retained.frame(160, 120).expect("initial frame");
    let target = by_id(retained.dom(), "target");
    let ids_before = generated_ids(&retained, target);
    let layout_generation = retained.layout_generation();

    retained.mutate_dom(|dom| {
        dom.set_attribute(
            by_id(dom, "target"),
            attr("style"),
            "background-color: blue",
        );
    });
    let retained_paint = retained.frame(160, 120).expect("repainted frame");

    assert_eq!(retained.layout_generation(), layout_generation);
    assert_eq!(generated_ids(&retained, target), ids_before);
    assert!(
        retained.identity_source.is_none() && !retained.layout_dirty,
        "the retained geometry was repainted directly rather than rebuilt",
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(160.0, 120.0));
    let fresh_paint = fresh.frame(160, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "paint-only reuse must match a fresh final-document layout",
    );
}

#[test]
fn positioned_inset_mutation_reuses_a_stable_fragment_subtree() {
    let initial = "<html><body><div id=containing><div id=positioned>target</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=containing><div id=positioned style=\"left: 70px\">target</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #containing { position: relative; width: 200px; height: 60px; } \
             #positioned { position: absolute; left: 10px; top: 5px; width: 40px; height: 20px; } \
             #outside { width: 80px; height: 20px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let positioned = by_id(retained.dom(), "positioned");
    let outside = by_id(retained.dom(), "outside");
    let positioned_ids = generated_ids(&retained, positioned);
    let outside_ids = generated_ids(&retained, outside);
    let layout_generation = retained.layout_generation();

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "positioned"), attr("style"), "left: 70px");
    });
    let retained_paint = retained.frame(240, 120).expect("repositioned frame");

    assert_eq!(retained.layout_generation(), layout_generation + 1);
    assert_eq!(generated_ids(&retained, positioned), positioned_ids);
    assert_eq!(generated_ids(&retained, outside), outside_ids);
    let rect = retained
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(positioned))
        .map(|fragment| fragment.physical_rect())
        .expect("repositioned fragment");
    assert_eq!(
        (rect.x, rect.y, rect.width, rect.height),
        (70.0, 5.0, 40.0, 20.0)
    );
    assert!(
        retained.identity_source.is_none() && !retained.layout_dirty,
        "the positioned fragment subtree was translated without a fresh layout",
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the retained positioned result must match a fresh final-document layout",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

/// An inset change on an absolute box holding a fixed box does not take the
/// retained translation: the fixed box's containing block, the viewport,
/// stays put, so the ordinary layout places the subtree.
#[test]
fn positioned_inset_mutation_over_a_fixed_box_keeps_it_on_the_viewport() {
    let initial = "<html><body><div id=positioned><div id=fixed></div></div></body></html>";
    let final_document = "<html><body><div id=positioned style=\"left: 70px\"><div id=fixed></div></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #positioned { position: absolute; left: 10px; top: 5px; width: 40px; height: 20px; } \
             #fixed { position: fixed; left: 0; top: 0; width: 30px; height: 10px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial frame");

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "positioned"), attr("style"), "left: 70px");
    });
    let retained_paint = retained.frame(240, 120).expect("repositioned frame");

    let rect = |id| {
        let node = by_id(retained.dom(), id);
        retained
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(node))
            .map(|fragment| {
                let rect = fragment.physical_rect();
                (rect.x, rect.y, rect.width, rect.height)
            })
            .expect(id)
    };
    assert_eq!(rect("positioned"), (70.0, 5.0, 40.0, 20.0));
    assert_eq!(rect("fixed"), (0.0, 0.0, 30.0, 10.0));
    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "the retained result must match a fresh final-document layout",
    );
}

#[test]
fn positioned_inset_reuse_updates_nested_scroll_range() {
    let initial =
        "<html><body><div id=scroller><div id=positioned>out of flow</div></div></body></html>";
    let final_document = "<html><body><div id=scroller><div id=positioned style=\"top: 300px\">out of flow</div></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body, div { margin: 0; padding: 0; } \
             #scroller { position: relative; width: 100px; height: 80px; overflow-y: auto; } \
             #positioned { position: absolute; left: 0; top: 200px; width: 100px; height: 20px; \
             font-size: 8px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(160.0, 120.0));
    bind_ahem_generics(&mut retained);
    retained.frame(160, 120).expect("initial frame");
    let positioned = by_id(retained.dom(), "positioned");
    let scroller = by_id(retained.dom(), "scroller");
    let positioned_ids = generated_ids(&retained, positioned);
    let layout_generation = retained.layout_generation();

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "positioned"), attr("style"), "top: 300px");
    });
    retained.frame(160, 120).expect("repositioned frame");

    assert_eq!(retained.layout_generation(), layout_generation + 1);
    assert_eq!(generated_ids(&retained, positioned), positioned_ids);
    let layout = retained.layout.as_ref().expect("repositioned layout");
    assert_eq!(retained.scroll_extent(layout, scroller), (0.0, 240.0));

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(160.0, 120.0));
    bind_ahem_generics(&mut fresh);
    fresh.frame(160, 120).expect("fresh final frame");
    let fresh_scroller = by_id(fresh.dom(), "scroller");
    let fresh_layout = fresh.layout.as_ref().expect("fresh final layout");
    assert_eq!(
        retained.scroll_extent(layout, scroller),
        fresh.scroll_extent(fresh_layout, fresh_scroller),
        "retained repositioning must keep nested scrolling equal to a fresh final layout",
    );
}

#[test]
fn positioned_leaf_geometry_mutation_resizes_the_retained_fragment() {
    let initial = "<html><body><div id=containing><canvas id=positioned width=\"80\" height=\"40\"></canvas></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=containing><canvas id=positioned width=\"80\" height=\"40\" style=\"left: 70px; width: 120px; height: 60px\"></canvas></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #containing { position: relative; width: 200px; height: 80px; } \
             #positioned { position: absolute; left: 10px; top: 5px; } \
             #outside { width: 80px; height: 20px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 120.0));
    retained.frame(240, 120).expect("initial retained frame");
    let positioned = by_id(retained.dom(), "positioned");
    let outside = by_id(retained.dom(), "outside");
    let positioned_ids = generated_ids(&retained, positioned);
    let outside_ids = generated_ids(&retained, outside);
    let layout_generation = retained.layout_generation();

    retained.mutate_dom(|dom| {
        dom.set_attribute(
            by_id(dom, "positioned"),
            attr("style"),
            "left: 70px; width: 120px; height: 60px",
        );
    });
    let retained_paint = retained.frame(240, 120).expect("resized frame");

    assert_eq!(retained.layout_generation(), layout_generation + 1);
    assert_eq!(generated_ids(&retained, positioned), positioned_ids);
    assert_eq!(generated_ids(&retained, outside), outside_ids);
    let rect = retained
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(positioned))
        .map(|fragment| fragment.physical_rect())
        .expect("resized fragment");
    assert_eq!(
        (rect.x, rect.y, rect.width, rect.height),
        (70.0, 5.0, 120.0, 60.0)
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 120.0));
    let fresh_paint = fresh.frame(240, 120).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "retained leaf resize must match a fresh final-document layout",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn positioned_text_leaf_resize_reformats_instead_of_reusing_shaped_text() {
    let initial = "<html><body><div id=containing><div id=positioned>one two three four five six</div></div><div id=outside>outside</div></body></html>";
    let final_document = "<html><body><div id=containing><div id=positioned style=\"width: 120px\">one two three four five six</div></div><div id=outside>outside</div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #containing { position: relative; width: 200px; height: 100px; } \
             #positioned { position: absolute; left: 10px; top: 5px; width: 70px; } \
             #outside { width: 80px; height: 20px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(240.0, 140.0));
    retained.frame(240, 140).expect("initial retained frame");

    retained.mutate_dom(|dom| {
        dom.set_attribute(by_id(dom, "positioned"), attr("style"), "width: 120px");
    });
    let retained_paint = retained.frame(240, 140).expect("reformatted frame");

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(240.0, 140.0));
    let fresh_paint = fresh.frame(240, 140).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
        "a text-bearing resize must reshape exactly like a fresh final layout",
    );
    assert_eq!(retained.content_height(0), fresh.content_height(0));
}

#[test]
fn positioned_leaf_resize_updates_nested_scroll_range() {
    let initial = "<html><body><div id=scroller><canvas id=positioned width=\"100\" height=\"20\"></canvas></div></body></html>";
    let final_document = "<html><body><div id=scroller><canvas id=positioned width=\"100\" height=\"20\" style=\"top: 200px; width: 120px; height: 60px\"></canvas></div></body></html>";
    let styles = || {
        StyleSet::cambium(&["html, body, div { margin: 0; padding: 0; } \
             #scroller { position: relative; width: 100px; height: 80px; overflow-y: auto; } \
             #positioned { position: absolute; left: 0; top: 100px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(initial);
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(160.0, 120.0));
    retained.frame(160, 120).expect("initial frame");
    let positioned = by_id(retained.dom(), "positioned");
    let scroller = by_id(retained.dom(), "scroller");
    let positioned_ids = generated_ids(&retained, positioned);
    let layout_generation = retained.layout_generation();

    retained.mutate_dom(|dom| {
        dom.set_attribute(
            by_id(dom, "positioned"),
            attr("style"),
            "top: 200px; width: 120px; height: 60px",
        );
    });
    retained.frame(160, 120).expect("resized frame");

    assert_eq!(retained.layout_generation(), layout_generation + 1);
    assert_eq!(generated_ids(&retained, positioned), positioned_ids);
    let layout = retained.layout.as_ref().expect("resized retained layout");
    assert_eq!(retained.scroll_extent(layout, scroller), (20.0, 180.0));

    let mut fresh_dom = ScriptedDom::from_serialized_document(final_document);
    let mut fresh_mutations = Vec::new();
    fresh_dom.drain_mutations(&mut fresh_mutations);
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(160.0, 120.0));
    fresh.frame(160, 120).expect("fresh final frame");
    let fresh_scroller = by_id(fresh.dom(), "scroller");
    let fresh_layout = fresh.layout.as_ref().expect("fresh final layout");
    assert_eq!(
        retained.scroll_extent(layout, scroller),
        fresh.scroll_extent(fresh_layout, fresh_scroller),
        "retained leaf resize must keep nested scrolling equal to a fresh final layout",
    );
}

#[test]
fn geometry_mutation_rejects_the_paint_only_reuse_path() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=target>target</div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #target { width: 100px; height: 20px; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    let layout_generation = document.layout_generation();

    document.mutate_dom(|dom| {
        let target = by_id(dom, "target");
        dom.set_attribute(target, attr("style"), "width: 120px");
    });
    document.frame(160, 120).expect("resized frame");

    assert_eq!(document.layout_generation(), layout_generation + 1);
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(by_id(document.dom(), "target")))
            .map(|fragment| fragment.width),
        Some(120.0),
        "a geometry change stays on the full K5g reconciliation path",
    );
}

#[test]
fn retained_document_uses_intrinsic_positioned_width_between_insets() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=containing><div id=positioned>MMMM MMMM MMMM MMMM MMMM MMMM MMMM MMMM</div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body, div { margin: 0; padding: 0; } \
             #containing { position: relative; width: 200px; } \
             #positioned { position: absolute; left: 10px; right: 20px; }"]),
        Device::screen(320.0, 240.0),
    );

    document.frame(320, 240).expect("positioned frame");
    let positioned = by_id(document.dom(), "positioned");
    let rect = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(positioned))
        .map(|fragment| fragment.physical_rect())
        .expect("positioned fragment");

    assert_eq!((rect.x, rect.width), (10.0, 170.0));
    assert!(
        rect.height > 20.0,
        "the second formatter pass rewraps content at Buckram's used width"
    );
}

#[test]
fn ordinary_paint_and_queries_borrow_retained_planes_until_sampling_needs_a_copy() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=target>target</div><div style='height: 240px'></div></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } #target { height: 20px; }"]),
        Device::screen(160.0, 80.0),
    );
    document.frame(160, 80).expect("initial frame");
    let target = by_id(document.dom(), "target");
    let layout = document.layout.as_ref().expect("retained layout");
    let style_owner = &layout.styles as *const _;
    let fragment_owner = &layout.fragments as *const _;
    assert!(matches!(
        document.sampled_paint_styles(layout),
        std::borrow::Cow::Borrowed(_)
    ));
    let active = document.sticky_layout(layout);
    assert!(matches!(&active, std::borrow::Cow::Borrowed(_)));
    assert!(std::ptr::eq(active.as_ref(), &layout.fragments));
    assert_eq!(document.hit_test(10.0, 10.0), Some(target));
    assert!(document.scroll_at(10.0, 10.0, 0.0, 30.0));
    document
        .paint_active_layout(160, 80)
        .expect("ordinary repaint");
    let layout = document
        .layout
        .as_ref()
        .expect("retained layout after repaint");
    assert_eq!(&layout.styles as *const _, style_owner);
    assert_eq!(&layout.fragments as *const _, fragment_owner);

    let base_opacity = layout
        .styles
        .get(target)
        .expect("target style")
        .get(PropertyId::Opacity);
    assert!(document.animate_opacity(target, 0.2, 0.8, 0.0, 1000.0));
    assert!(document.pump(500.0));
    let layout = document.layout.as_ref().expect("retained animated layout");
    let sampled = document.sampled_paint_styles(layout);
    assert!(matches!(&sampled, std::borrow::Cow::Owned(_)));
    assert_ne!(
        sampled
            .get(target)
            .expect("sampled style")
            .get(PropertyId::Opacity),
        base_opacity
    );
    document
        .paint_active_layout(160, 80)
        .expect("animation repaint");
    let layout = document
        .layout
        .as_ref()
        .expect("retained layout after animation");
    assert_eq!(
        layout
            .styles
            .get(target)
            .expect("base style")
            .get(PropertyId::Opacity),
        base_opacity
    );
    assert_eq!(&layout.styles as *const _, style_owner);
    assert_eq!(&layout.fragments as *const _, fragment_owner);
}

#[test]
fn sticky_scrolls_its_retained_fragment_without_relayout() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=spacer></div><div id=sticky>sticky</div><div id=tail></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #spacer { height: 120px; } \
             #sticky { position: sticky; top: 0; height: 20px; } #tail { height: 180px; }",
        ]),
        Device::screen(160.0, 80.0),
    );
    document.frame(160, 80).expect("initial sticky frame");
    let sticky = by_id(document.dom(), "sticky");
    let before_ids = generated_ids(&document, sticky);
    let static_rect = document
        .layout
        .as_ref()
        .and_then(|layout| layout.fragments.get(sticky))
        .map(|fragment| fragment.physical_rect())
        .expect("static sticky fragment");
    assert_eq!(static_rect.y, 120.0);

    assert!(document.scroll_by(0.0, 150.0));
    document.frame(160, 80).expect("scrolled sticky frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    assert!(matches!(&active, std::borrow::Cow::Owned(_)));
    let sticky_rect = active
        .get(sticky)
        .map(|fragment| fragment.physical_rect())
        .expect("active sticky fragment");
    assert_eq!(sticky_rect.y, 150.0);
    assert_eq!(sticky_rect.y - document.scroll().1, 0.0);
    assert_eq!(generated_ids(&document, sticky), before_ids);
    assert_eq!(
        document
            .layout
            .as_ref()
            .and_then(|layout| layout.fragments.get(sticky))
            .map(|fragment| fragment.physical_rect()),
        Some(static_rect),
        "scrolling never mutates the retained normal-flow base layout",
    );
    assert!(
        !document.layout_dirty,
        "scroll repaint did not trigger relayout"
    );
}

#[test]
fn sticky_uses_the_nearest_nested_scrollport_offset() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=content><div id=spacer></div><div id=sticky>sticky</div><div id=tail></div></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #scroller { height: 80px; overflow-y: auto; } \
             #spacer { height: 120px; } #sticky { position: sticky; top: 0; height: 20px; } \
             #tail { height: 180px; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document
        .frame(160, 120)
        .expect("initial nested sticky frame");
    let scroller = by_id(document.dom(), "scroller");
    let sticky = by_id(document.dom(), "sticky");

    assert!(document.scroll_at(10.0, 10.0, 0.0, 150.0));
    assert_eq!(
        document.element_scroll().get(&scroller),
        Some(&(0.0, 150.0))
    );
    document.frame(160, 120).expect("nested sticky frame");

    let active = document.sticky_layout(document.layout.as_ref().expect("retained layout"));
    let sticky_rect = active
        .get(sticky)
        .map(|fragment| fragment.physical_rect())
        .expect("active nested sticky fragment");
    assert_eq!(sticky_rect.y, 150.0);
    assert_eq!(sticky_rect.y - document.element_scroll()[&scroller].1, 0.0);
}

#[test]
fn accessible_reveal_unwinds_active_nested_scrollports_inside_out() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=outer><div id=outer-top></div><div id=inner><div id=target>target</div><div id=inner-tail></div></div><div id=outer-tail></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #outer { width: 100px; height: 80px; overflow-y: auto; } \
             #outer-top { height: 40px; } \
             #inner { width: 80px; height: 80px; overflow-y: auto; } \
             #target { height: 20px; } \
             #inner-tail, #outer-tail { height: 160px; }"]),
        Device::screen(160.0, 120.0),
    );
    document
        .frame(160, 120)
        .expect("initial nested-scroll frame");
    let outer = by_id(document.dom(), "outer");
    let inner = by_id(document.dom(), "inner");
    let target = by_id(document.dom(), "target");
    document.nested_scroll.insert(outer, (0.0, 120.0));
    document.nested_scroll.insert(inner, (0.0, 60.0));

    assert!(
        document.cached.is_some(),
        "the completed frame populated paint cache"
    );
    assert!(document.scroll_accessible_node_into_view(target));
    assert_eq!(document.element_scroll().get(&inner), Some(&(0.0, 0.0)));
    assert_eq!(document.element_scroll().get(&outer), Some(&(0.0, 40.0)));
    assert_eq!(
        document.fragment_rect(target),
        Some([0.0, 0.0, 80.0, 20.0]),
        "the target is visible inside the final outer scrollport viewport"
    );
    assert!(
        document.cached.is_none(),
        "revealing invalidates only paint cache"
    );
    assert!(
        !document.scroll_accessible_node_into_view(target),
        "an already revealed target has no active nested offset to change"
    );
    assert!(!document.scroll_accessible_node_into_view(document.dom().document()));
}

#[test]
fn accessible_pointer_target_uses_the_visible_clipped_hit_descendant() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=before></div><a id=target href=/next><span id=label>Open</span></a><div id=tail></div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #scroller { width: 100px; height: 40px; overflow-y: auto; } #before { height: 30px; } #target, #label { display: block; width: 100px; height: 40px; } #tail { height: 120px; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial clipped frame");
    let scroller = by_id(document.dom(), "scroller");
    let target = by_id(document.dom(), "target");
    let label = by_id(document.dom(), "label");
    document.nested_scroll.insert(scroller, (0.0, 45.0));

    let point = document
        .accessible_pointer_target(target)
        .expect("the partly visible link has a retained pointer target");
    assert!(point.1 > 0.0 && point.1 < 25.0, "visible point: {point:?}");
    assert_eq!(
        document.hit_test(point.0, point.1),
        Some(label),
        "the chosen point resolves to the link's painted descendant"
    );
    assert_eq!(
        document.click_at(point.0, point.1),
        ClickOutcome::Navigate("/next".to_owned()),
        "ordinary Livery pointer activation follows the same retained hit"
    );

    document.nested_scroll.insert(scroller, (0.0, 71.0));
    assert_eq!(
        document.accessible_pointer_target(target),
        None,
        "a fully clipped link has no host-guessable pointer coordinate"
    );

    let mut blocked_dom = ScriptedDom::from_serialized_document(
        "<html><body><a id=target href=/blocked>Blocked</a></body></html>",
    );
    let mut blocked_mutations = Vec::new();
    blocked_dom.drain_mutations(&mut blocked_mutations);
    let mut blocked = LiveryDocument::new(
        blocked_dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; padding: 0; } #target { display: block; width: 100px; height: 40px; pointer-events: none; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    blocked.frame(160, 120).expect("pointer-events frame");
    assert_eq!(
        blocked.accessible_pointer_target(by_id(blocked.dom(), "target")),
        None,
        "a pointer-events-disabled target cannot mint a host pointer action"
    );
}

#[test]
fn positioned_descendant_extends_its_scroll_container_range() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=scroller><div id=positioned>out of flow</div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             #scroller { position: relative; width: 100px; height: 80px; overflow-y: auto; } \
             #positioned { position: absolute; top: 200px; width: 100px; height: 20px; \
             font-size: 8px; }"]),
        Device::screen(160.0, 120.0),
    );
    bind_ahem_generics(&mut document);
    document.frame(160, 120).expect("positioned overflow frame");
    let scroller = by_id(document.dom(), "scroller");
    let layout = document.layout.as_ref().expect("retained layout");
    assert_eq!(document.scroll_extent(layout, scroller), (0.0, 140.0));

    assert!(document.scroll_at(10.0, 10.0, 0.0, 200.0));
    assert_eq!(
        document.element_scroll().get(&scroller),
        Some(&(0.0, 140.0)),
        "the positioned fragment contributes to the container's scrollable overflow"
    );
}

#[test]
fn transferred_subtree_pending_mutations_damage_both_retained_documents() {
    let styles = || {
        StyleSet::cambium(&[
            "html, body { margin:0; padding:0; } #holder { display:flex; width:160px; } p { width:40px; height:20px; background:red; } p:empty { background:blue; }",
        ])
    };
    let make = |html: &str| {
        let mut dom = ScriptedDom::from_serialized_document(html);
        dom.drain_mutations(&mut Vec::new());
        LiveryDocument::new(dom, styles(), Device::screen(160.0, 120.0))
    };
    let mut source = make(
        "<html><body><div id=holder><p id=moved>old</p><p id=stay>stay</p></div></body></html>",
    );
    let mut destination = make("<html><body><div id=holder></div></body></html>");
    source.frame(160, 120).unwrap();
    destination.frame(160, 120).unwrap();
    let node = by_id(&source.dom, "moved");
    let text = source.dom.dom_children(node).next().unwrap();
    let former_parent = by_id(&source.dom, "holder");
    let new_parent = by_id(&destination.dom, "holder");
    source.dom.set_text(text, "changed");
    source.dom.set_attribute(node, attr("class"), "changed");
    source.dom.remove_child(node);
    let before = format!("{:?}", source.dom.pending_mutations());
    source
        .dom
        .transfer_detached_subtree_preserving_mutations_to(&mut destination.dom, node)
        .unwrap();
    assert_eq!(format!("{:?}", source.dom.pending_mutations()), before);
    destination.dom.append_child(new_parent, node);
    let mut removed = Vec::new();
    let mut inserted = Vec::new();
    source.dom.drain_mutations(&mut removed);
    destination.dom.drain_mutations(&mut inserted);
    assert!(
        removed
            .iter()
            .any(|m| matches!(m, DomMutation::CharacterDataChanged { node } if *node == text))
    );
    assert!(removed.iter().any(|m| matches!(m, DomMutation::Removed { node: id, former_parent: parent } if *id == node && *parent == former_parent)));
    assert!(inserted.iter().any(|m| matches!(m, DomMutation::Inserted { node: id, parent } if *id == node && *parent == new_parent)));
    source.apply_dom_mutations(&removed);
    destination.apply_dom_mutations(&inserted);
    assert_eq!(
        source.last_layout_damage().unwrap().roots,
        vec![former_parent]
    );
    assert_eq!(
        destination.last_layout_damage().unwrap().roots,
        vec![new_parent]
    );
    source.frame(160, 120).unwrap();
    destination.frame(160, 120).unwrap();
    assert!(source.style_session.styles().get(node).is_none());
    assert_eq!(destination.dom.text(text), Some("changed"));
    assert!(!generated_ids(&destination, node).is_empty());
}

/// A document with `inside text` in a span of the given display, between
/// plain text, framed at 400 x 120.
fn inline_atom_document(display: &str) -> (LiveryDocument<ScriptedDom>, NodeId, NodeId) {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div>before <span id=atom>inside text</span> after</div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let sheet = format!("html, body {{ margin: 0; }} #atom {{ display: {display}; }}");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[sheet.as_str()]),
        Device::screen(400.0, 120.0),
    );
    let atom = by_id(document.dom(), "atom");
    let source = document
        .dom()
        .dom_children(atom)
        .find(|node| document.dom().kind(*node) == NodeKind::Text)
        .expect("atom text source");
    document.frame(400, 120).expect("frame");
    (document, atom, source)
}

/// The glyph count of each text run the frame paints.
fn painted_runs(document: &mut LiveryDocument<ScriptedDom>) -> Vec<usize> {
    document
        .frame(400, 120)
        .expect("frame")
        .commands()
        .iter()
        .filter_map(|command| match command {
            paint_list_api::PaintCmd::DrawText(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .collect()
}

/// A known local font keeps control glyph assertions independent of system
/// fallback. No text node or button is added to seed the control's projection.
fn form_control_paint_document(
    dom: ScriptedDom,
    sheet: &str,
    width: f32,
    height: f32,
) -> LiveryDocument<ScriptedDom> {
    let sheet = format!(
        "@font-face {{ font-family: forms-ahem; src: url(/forms-ahem.ttf); }} input, textarea {{ font: 16px/24px forms-ahem; }} {sheet}"
    );
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[&sheet]),
        Device::screen(width, height),
    );
    document.set_font_resource(
        "/forms-ahem.ttf",
        include_bytes!("../../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec(),
    );
    document
}

#[test]
fn hidden_ancestor_suppresses_virtual_control_text() {
    let dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=hidden><input id=field value=unpainted></div></body></html>",
    );
    let mut document = form_control_paint_document(
        dom,
        "#hidden { display:none; } #field { display:block; width:180px; height:28px; }",
        240.0,
        100.0,
    );
    let frame = document.frame(240, 100).expect("hidden control frame");
    assert!(
        !frame
            .commands()
            .iter()
            .any(|command| matches!(command, paint_list_api::PaintCmd::DrawText(_))),
        "a child's explicit display cannot bypass its display:none ancestor"
    );
}

#[test]
fn live_control_text_updates_after_hiding_and_showing_with_a_retained_neighbor() {
    let dom = ScriptedDom::from_serialized_document(
        "<html><body><input id=field value=cedar><input id=neighbor value=birch></body></html>",
    );
    let field = by_id(&dom, "field");
    let mut document = form_control_paint_document(
        dom,
        "html, body { margin:0; } input { width:160px; height:28px; }",
        400.0,
        120.0,
    );
    assert_eq!(painted_runs(&mut document).iter().sum::<usize>(), 10);

    document.mutate_dom(|dom| {
        dom.set_attribute(field, attr("style"), "display:none");
    });
    assert_eq!(painted_runs(&mut document).iter().sum::<usize>(), 5);

    document.mutate_dom(|dom| {
        let mut state = dom.form_control_state(field).expect("hidden input state");
        state.value = "ash".to_owned();
        state.dirty_value = true;
        assert!(dom.set_form_control_state(field, state));
    });
    assert_eq!(painted_runs(&mut document).iter().sum::<usize>(), 5);

    document.mutate_dom(|dom| {
        dom.set_attribute(field, attr("style"), "display:inline-block");
    });
    assert_eq!(painted_runs(&mut document).iter().sum::<usize>(), 8);
    assert_eq!(
        document
            .dom()
            .attribute(field, &Namespace::default(), &LocalName::from("value")),
        Some("cedar")
    );
}

#[test]
fn password_input_masks_character_clusters_without_retaining_secret_text() {
    let secret = "e\u{0301}👩‍👩‍👧‍👦🇺🇸";
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><input id=field type=password value=default placeholder=hint></body></html>",
    );
    let field = by_id(&dom, "field");
    let mut state = dom.form_control_state(field).expect("password state");
    state.value = secret.to_owned();
    state.dirty_value = true;
    assert!(dom.set_form_control_state(field, state));
    let mut document = form_control_paint_document(
        dom,
        "html, body { margin:0; } input { width:160px; height:28px; }",
        400.0,
        120.0,
    );
    assert_eq!(painted_runs(&mut document).iter().sum::<usize>(), 3);
    let text = document
        .layout
        .as_ref()
        .expect("password frame")
        .fragments
        .text_frame()
        .expect("retained masked text");
    assert!(text.find_text_range("•••").is_some());
    assert!(text.find_text_range(secret).is_none());
    assert_eq!(
        document.dom().form_control_state(field).unwrap().value,
        secret
    );
    assert_eq!(
        document
            .dom()
            .attribute(field, &Namespace::default(), &LocalName::from("value")),
        Some("default")
    );

    document.mutate_dom(|dom| {
        let mut state = dom.form_control_state(field).expect("password state");
        state.value.clear();
        assert!(dom.set_form_control_state(field, state));
    });
    assert_eq!(painted_runs(&mut document).iter().sum::<usize>(), 4);
    assert!(
        document
            .layout
            .as_ref()
            .unwrap()
            .fragments
            .text_frame()
            .unwrap()
            .find_text_range("•••")
            .is_none()
    );
}

#[test]
fn live_input_value_paints_without_replacing_its_default_attribute() {
    let dom = ScriptedDom::from_serialized_document(
        "<html><body><input id=field value=default></body></html>",
    );
    let field = by_id(&dom, "field");
    let mut document = form_control_paint_document(
        dom,
        "html, body { margin: 0; } input { width: 180px; height: 28px; }",
        240.0,
        100.0,
    );
    let initial = document
        .frame(240, 100)
        .expect("initial default-value frame");
    let initial_glyphs = initial
        .commands()
        .iter()
        .filter_map(|command| match command {
            paint_list_api::PaintCmd::DrawText(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(
        initial_glyphs,
        "default".chars().count(),
        "control fragment {:?}, shapes {}, retained fonts {}",
        document
            .layout
            .as_ref()
            .unwrap()
            .fragments
            .principal_fragment(field),
        document.text.shape_count(),
        document.text.retained_font_count()
    );

    document.mutate_dom(|dom| {
        let mut state = dom.form_control_state(field).expect("input state");
        state.value = "current value".to_owned();
        state.dirty_value = true;
        assert!(dom.set_form_control_state(field, state));
    });
    let commands = document
        .frame(240, 100)
        .expect("live-value frame")
        .commands()
        .to_vec();
    assert_eq!(
        document
            .dom()
            .attribute(field, &Namespace::default(), &LocalName::from("value")),
        Some("default")
    );
    let painted = commands
        .iter()
        .filter_map(|command| match command {
            paint_list_api::PaintCmd::DrawText(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(painted, "current value".chars().count());
    assert!(
        document.dom().dom_children(field).next().is_none(),
        "input has no value child text"
    );
}

#[test]
fn live_input_text_is_clipped_to_its_content_box_and_uses_only_current_value() {
    let current_value = "WWWWWWWWWWWWWWWWWWWW";
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><input id=field value=author-default></body></html>",
    );
    let field = by_id(&dom, "field");
    let mut state = dom.form_control_state(field).expect("input state");
    state.value = current_value.to_owned();
    state.dirty_value = true;
    assert!(dom.set_form_control_state(field, state));

    let mut document = form_control_paint_document(
        dom,
        "html, body { margin: 0; } input { width:40px; height:24px; padding:0; border:0; }",
        120.0,
        80.0,
    );
    let list = document.frame(120, 80).expect("frame");
    assert_eq!(
        document
            .dom()
            .attribute(field, &Namespace::default(), &LocalName::from("value")),
        Some("author-default")
    );
    let commands = list.commands();
    let draw_index = commands
        .iter()
        .position(|command| matches!(command, paint_list_api::PaintCmd::DrawText(_)))
        .expect("the current input value paints");
    let paint_list_api::PaintCmd::DrawText(run) = &commands[draw_index] else {
        unreachable!();
    };
    assert_eq!(run.glyphs.len(), current_value.chars().count());
    let content_rect = run.placement.bounds;
    let clip_index = commands[..draw_index]
        .iter()
        .rposition(|command| {
            matches!(
                command,
                paint_list_api::PaintCmd::PushClip(paint_list_api::ClipSpec {
                    kind: paint_list_api::ClipKind::Rect(rect),
                }) if *rect == content_rect
            )
        })
        .expect("control text is enclosed by its exact content-box clip");
    assert!(clip_index < draw_index);
    assert!(
        matches!(
            commands.get(draw_index + 1),
            Some(paint_list_api::PaintCmd::PopClip)
        ),
        "the input clip closes immediately after its text run"
    );
    assert!(
        run.glyphs
            .last()
            .is_some_and(|glyph| glyph.point.x > content_rect.max.x),
        "the long live value overflows the control before the content clip: {content_rect:?}"
    );
}

#[test]
fn live_textarea_value_projects_multiline_text_and_preserves_author_children() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><textarea id=field>author default</textarea></body></html>",
    );
    let field = by_id(&dom, "field");
    let mut state = dom.form_control_state(field).expect("textarea state");
    state.value = "line one\nline two".to_owned();
    state.dirty_value = true;
    assert!(dom.set_form_control_state(field, state));

    let mut document = form_control_paint_document(
        dom,
        "html, body { margin: 0; } textarea { width: 180px; height: 60px; }",
        240.0,
        100.0,
    );
    assert_eq!(
        document
            .dom()
            .dom_children(field)
            .filter_map(|child| document.dom().text(child))
            .collect::<String>(),
        "author default"
    );
    let frame = document.frame(240, 100).expect("frame");
    let painted = frame
        .commands()
        .iter()
        .filter_map(|command| match command {
            paint_list_api::PaintCmd::DrawText(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(
        painted,
        "line one\nline two"
            .chars()
            .filter(|character| *character != '\n')
            .count()
    );
    let line_bounds = document
        .layout
        .as_ref()
        .expect("completed frame")
        .fragments
        .text_frame()
        .and_then(|text| text.line_bounds(field))
        .expect("virtual textarea lines");
    assert!(
        line_bounds.height > 24.0,
        "newline creates multiple retained lines: {line_bounds:?}"
    );
}

#[test]
fn empty_live_input_projects_placeholder_instead_of_default_value() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><input id=field value=default placeholder=hint></body></html>",
    );
    let field = by_id(&dom, "field");
    let mut state = dom.form_control_state(field).expect("input state");
    state.value.clear();
    state.dirty_value = true;
    assert!(dom.set_form_control_state(field, state));

    let mut document = form_control_paint_document(
        dom,
        "html, body { margin: 0; } input { width: 120px; height: 28px; }",
        180.0,
        100.0,
    );
    let painted = document
        .frame(180, 100)
        .expect("frame")
        .commands()
        .iter()
        .filter_map(|command| match command {
            paint_list_api::PaintCmd::DrawText(run) => Some(run.glyphs.len()),
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(painted, "hint".chars().count());
}

#[test]
fn css_checked_reads_live_checkbox_state_instead_of_the_default_attribute() {
    fn checkbox_color(checked_attr: bool, checked_state: bool) -> paint_list_api::ColorF {
        let checked = if checked_attr { " checked" } else { "" };
        let html = format!("<html><body><input id=field type=checkbox{checked}></body></html>");
        let mut dom = ScriptedDom::from_serialized_document(&html);
        let field = by_id(&dom, "field");
        let mut state = dom.form_control_state(field).expect("checkbox state");
        state.checked = checked_state;
        state.dirty_checkedness = true;
        assert!(dom.set_form_control_state(field, state));

        let mut document = LiveryDocument::new(
            dom,
            StyleSet::cambium(&[
                "html, body { margin: 0; } input { display:block; width:50px; height:24px; background:#f00; } input:checked { background:#0f0; }",
            ]),
            Device::screen(120.0, 80.0),
        );
        let list = document.frame(120, 80).expect("frame");
        let colors = list
            .commands()
            .iter()
            .filter_map(|command| match command {
                paint_list_api::PaintCmd::DrawRect(rect) => Some(rect.color),
                _ => None,
            })
            .collect::<Vec<_>>();
        let red = paint_list_api::ColorF::new(1.0, 0.0, 0.0, 1.0);
        let green = paint_list_api::ColorF::new(0.0, 1.0, 0.0, 1.0);
        if checked_state {
            assert!(
                colors.contains(&green),
                "live checked state matches :checked: {colors:?}"
            );
            assert!(!colors.contains(&red), "checked rule wins: {colors:?}");
        } else {
            assert!(
                colors.contains(&red),
                "ordinary input background paints: {colors:?}"
            );
            assert!(
                !colors.contains(&green),
                "stale checked attr is ignored: {colors:?}"
            );
        }
        if checked_state { green } else { red }
    }

    assert_eq!(
        checkbox_color(true, false),
        paint_list_api::ColorF::new(1.0, 0.0, 0.0, 1.0)
    );
    assert_eq!(
        checkbox_color(false, true),
        paint_list_api::ColorF::new(0.0, 1.0, 0.0, 1.0)
    );
}

#[test]
fn css_validation_selectors_track_candidate_and_user_validity() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><form id=form><fieldset><input id=field required minlength=2></fieldset></form></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let field = by_id(&dom, "field");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin: 0; } input, form, fieldset { display:block; width:50px; height:24px; background:#f00; } input:user-invalid { background:#00f; } input:user-valid { background:#00f; } form:invalid { background:#0f0; } form:valid { background:#f0f; } fieldset:invalid { background:#ff0; }",
        ]),
        Device::screen(120.0, 80.0),
    );
    let colors = |document: &mut LiveryDocument<ScriptedDom>| {
        document
            .frame(120, 80)
            .expect("frame")
            .commands()
            .iter()
            .filter_map(|command| match command {
                paint_list_api::PaintCmd::DrawRect(rect) => Some(rect.color),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let initial = colors(&mut document);
    let red = paint_list_api::ColorF::new(1.0, 0.0, 0.0, 1.0);
    let blue = paint_list_api::ColorF::new(0.0, 0.0, 1.0, 1.0);
    let green = paint_list_api::ColorF::new(0.0, 1.0, 0.0, 1.0);
    let yellow = paint_list_api::ColorF::new(1.0, 1.0, 0.0, 1.0);
    let magenta = paint_list_api::ColorF::new(1.0, 0.0, 1.0, 1.0);
    assert!(
        initial.contains(&red),
        "required empty control is invalid: {initial:?}"
    );
    assert!(
        initial.contains(&green),
        "form aggregates invalid descendants: {initial:?}"
    );
    assert!(
        initial.contains(&yellow),
        "fieldset aggregates invalid descendants: {initial:?}"
    );
    assert!(
        !initial.contains(&blue),
        "user-invalid waits until user validity: {initial:?}"
    );

    document.mutate_dom(|dom| {
        assert!(dom.set_form_control_user_value(field, "x", Some(1), Some(1)));
        assert!(dom.commit_form_control_user_edit(field));
    });
    let touched_invalid = colors(&mut document);
    assert!(
        touched_invalid.contains(&blue),
        "user-invalid follows committed invalid user input: {touched_invalid:?}"
    );

    document.mutate_dom(|dom| {
        assert!(dom.set_form_control_user_value(field, "ok", Some(2), Some(2)));
        assert!(dom.commit_form_control_user_edit(field));
    });
    let edited = colors(&mut document);
    assert!(
        edited.contains(&blue),
        "user-valid follows the committed valid value: {edited:?}"
    );
    assert!(
        edited.contains(&magenta),
        "form becomes valid when all owned candidates are valid: {edited:?}"
    );

    let form = by_id(document.dom(), "form");
    let (new_control, _) = document.mutate_dom(|dom| {
        let control = dom.create_element(QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from("input"),
        ));
        dom.set_attribute(control, attr("required"), "");
        dom.append_child(form, control);
        control
    });
    let inserted = colors(&mut document);
    assert!(
        inserted.contains(&green),
        "inserting a required candidate invalidates its form aggregate: {inserted:?}"
    );
    assert!(
        !inserted.contains(&magenta),
        "stale :valid form styling is removed after insertion: {inserted:?}"
    );

    document.mutate_dom(|dom| dom.remove(new_control));
    let removed = colors(&mut document);
    assert!(
        removed.contains(&magenta),
        "removing the candidate restores form validity: {removed:?}"
    );
}

#[test]
fn option_selectedness_restyles_the_external_select_form_owner() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><form id=form></form><section><select id=select form=form required><option value=''></option><option id=choice value=ok>ok</option></select></section></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let choice = by_id(&dom, "choice");
    let form = by_id(&dom, "form");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin:0; } form { display:block; height:24px; } form:invalid { width:40px; background:#f00; } form:valid { width:80px; background:#0f0; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    assert_eq!(
        document
            .style_session
            .styles()
            .computed_style(form, "width"),
        Some("40px".to_owned()),
    );
    document.mutate_dom(|dom| {
        assert!(dom.set_option_selected_by_script(choice, true));
    });
    assert_eq!(
        document
            .style_session
            .styles()
            .computed_style(form, "width"),
        Some("80px".to_owned()),
        "selectedness invalidates the form outside the select's ancestor chain",
    );
    let damage = document.last_layout_damage().expect("DOM damage");
    let form_root = document.formatting_damage_root(form);
    assert!(
        damage.roots.contains(&form_root),
        "the form's formatting root must receive retained damage: {damage:?}",
    );
    let paint = document.frame(160, 120).expect("updated frame");
    assert!(paint.commands().iter().any(|command| {
        matches!(command, paint_list_api::PaintCmd::DrawRect(rect)
            if rect.color == paint_list_api::ColorF::new(0.0, 1.0, 0.0, 1.0))
    }));
    document.mutate_dom(|dom| {
        assert!(dom.set_select_selected_index(by_id(dom, "select"), 0));
    });
    assert_eq!(
        document
            .style_session
            .styles()
            .computed_style(form, "width"),
        Some("40px".to_owned()),
        "returning to the placeholder invalidates the form again",
    );
}

#[test]
fn non_form_id_blocker_restyles_external_form_association() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=blocker></div><form id=target></form><input id=control form=target required></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let blocker = by_id(&dom, "blocker");
    let form = by_id(&dom, "target");
    let control = by_id(&dom, "control");
    assert_eq!(dom.form_control_form_owner(control), Some(form));
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin:0; } form { display:block; height:24px; } form:invalid { width:40px; background:#f00; } form:valid { width:80px; background:#0f0; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    let width = |document: &LiveryDocument<ScriptedDom>| {
        document
            .style_session
            .styles()
            .computed_style(form, "width")
    };
    assert_eq!(width(&document), Some("40px".to_owned()));

    document.mutate_dom(|dom| dom.set_attribute(blocker, attr("id"), "target"));
    assert_eq!(document.dom().form_control_form_owner(control), None);
    assert_eq!(
        width(&document),
        Some("80px".to_owned()),
        "the earlier non-form ID match removes the control from form validity",
    );

    document.mutate_dom(|dom| dom.set_attribute(blocker, attr("id"), "blocker"));
    assert_eq!(document.dom().form_control_form_owner(control), Some(form));
    assert_eq!(
        width(&document),
        Some("40px".to_owned()),
        "restoring the ID restores external form ownership and invalidity",
    );
}

#[test]
fn moving_selected_placeholder_option_restyles_select_without_selectedness_change() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><select id=select required><optgroup id=group><option id=empty value='' selected></option><option value=ok>ok</option></optgroup></select></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let select = by_id(&dom, "select");
    let group = by_id(&dom, "group");
    let empty = by_id(&dom, "empty");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin:0; } select { display:block; height:24px; } select:invalid { width:40px; background:#f00; } select:valid { width:80px; background:#0f0; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    let width = |document: &LiveryDocument<ScriptedDom>| {
        document
            .style_session
            .styles()
            .computed_style(select, "width")
    };
    assert_eq!(width(&document), Some("80px".to_owned()));
    assert!(
        document
            .dom()
            .option_selected_state(empty)
            .unwrap()
            .selected
    );

    document.mutate_dom(|dom| dom.insert_before(select, empty, Some(group)));
    assert!(
        document
            .dom()
            .option_selected_state(empty)
            .unwrap()
            .selected
    );
    assert_eq!(
        width(&document),
        Some("40px".to_owned()),
        "moving the selected empty option out of optgroup makes it the placeholder",
    );

    document.mutate_dom(|dom| dom.append_child(group, empty));
    assert!(
        document
            .dom()
            .option_selected_state(empty)
            .unwrap()
            .selected
    );
    assert_eq!(
        width(&document),
        Some("80px".to_owned()),
        "returning the unchanged selection to optgroup clears placeholder status",
    );
}

#[test]
fn radio_group_validity_restyles_separate_fieldset_and_group_attributes() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><form id=owner></form><section><fieldset id=first-set><input id=first type=radio name=group form=owner></fieldset><fieldset id=peer-set><input id=peer type=radio name=group form=owner required></fieldset></section></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let first = by_id(&dom, "first");
    let peer = by_id(&dom, "peer");
    let peer_set = by_id(&dom, "peer-set");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin:0; } fieldset { display:block; height:24px; } fieldset:invalid { width:40px; background:#f00; } fieldset:valid { width:80px; background:#0f0; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    let width = |document: &LiveryDocument<ScriptedDom>| {
        document
            .style_session
            .styles()
            .computed_style(peer_set, "width")
    };
    assert_eq!(width(&document), Some("40px".to_owned()));

    document.mutate_dom(|dom| assert!(dom.set_form_control_checked(first, true)));
    assert_eq!(
        width(&document),
        Some("80px".to_owned()),
        "checking the radio makes the required peer valid across fieldsets",
    );
    let damage = document.last_layout_damage().expect("radio damage");
    assert!(
        damage
            .roots
            .contains(&document.formatting_damage_root(document.dom().document()))
    );
    let checked_paint = document.frame(160, 120).expect("checked radio frame");
    assert!(checked_paint.commands().iter().any(|command| {
        matches!(command, paint_list_api::PaintCmd::DrawRect(rect)
            if rect.color == paint_list_api::ColorF::new(0.0, 1.0, 0.0, 1.0))
    }));

    document.mutate_dom(|dom| assert!(dom.set_form_control_checked(first, false)));
    assert_eq!(width(&document), Some("40px".to_owned()));
    document.mutate_dom(|dom| dom.remove_attribute(peer, attr("required")));
    assert_eq!(
        width(&document),
        Some("80px".to_owned()),
        "changing requiredness invalidates the radio group tree",
    );
    document.mutate_dom(|dom| dom.set_attribute(peer, attr("required"), ""));
    assert_eq!(width(&document), Some("40px".to_owned()));

    document.mutate_dom(|dom| assert!(dom.set_form_control_checked(first, true)));
    assert_eq!(width(&document), Some("80px".to_owned()));
    document.mutate_dom(|dom| dom.set_attribute(first, attr("name"), "other"));
    assert_eq!(
        width(&document),
        Some("40px".to_owned()),
        "renaming a checked radio separates the required peer from its group",
    );
    document.mutate_dom(|dom| dom.set_attribute(first, attr("name"), "group"));
    assert_eq!(width(&document), Some("80px".to_owned()));

    document.mutate_dom(|dom| dom.set_attribute(first, attr("type"), "text"));
    assert_eq!(
        width(&document),
        Some("40px".to_owned()),
        "changing a radio's type invalidates its former group",
    );
}

#[test]
fn radio_group_membership_restyles_peer_without_form_or_fieldset() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><section id=first-section><input id=first type=radio name=group></section><section><input id=peer type=radio name=group required></section></body></html>",
    );
    let detached_section = dom.create_element(QualName::new(
        None,
        Namespace::from("http://www.w3.org/1999/xhtml"),
        LocalName::from("section"),
    ));
    dom.drain_mutations(&mut Vec::new());
    let first = by_id(&dom, "first");
    let first_section = by_id(&dom, "first-section");
    let peer = by_id(&dom, "peer");
    dom.set_form_control_checked(first, true);
    dom.drain_mutations(&mut Vec::new());
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[
            "html, body { margin:0; } input { display:block; height:24px; } input:invalid { width:40px; background:#f00; } input:valid { width:80px; background:#0f0; }",
        ]),
        Device::screen(160.0, 120.0),
    );
    document.frame(160, 120).expect("initial frame");
    let width = |document: &LiveryDocument<ScriptedDom>| {
        document
            .style_session
            .styles()
            .computed_style(peer, "width")
    };
    assert_eq!(width(&document), Some("80px".to_owned()));

    // ScriptedDom retires nodes on remove(), so move the same checked node to
    // a detached tree to model leaving and rejoining this radio group's tree.
    document.mutate_dom(|dom| dom.append_child(detached_section, first));
    assert_eq!(
        width(&document),
        Some("40px".to_owned()),
        "removing the checked radio makes its required peer invalid",
    );
    document.mutate_dom(|dom| dom.append_child(first_section, first));
    assert_eq!(
        width(&document),
        Some("80px".to_owned()),
        "reinserting the checked radio restores the peer's valid group",
    );
}

#[test]
fn shared_mutation_dependencies_match_fresh_selectors_and_geometry() {
    fn compare(
        label: &str,
        initial: &str,
        css: &str,
        target_id: &str,
        before_width: &str,
        after_width: &str,
        mutate: fn(&mut ScriptedDom),
    ) {
        let mut retained_dom = ScriptedDom::from_serialized_document(initial);
        retained_dom.drain_mutations(&mut Vec::new());
        let mut retained = LiveryDocument::new(
            retained_dom,
            StyleSet::cambium(&[css]),
            Device::screen(200.0, 160.0),
        );
        retained.frame(200, 160).expect("initial retained frame");
        let target = by_id(retained.dom(), target_id);
        assert_eq!(
            retained
                .style_session
                .styles()
                .computed_style(target, "width"),
            Some(before_width.to_owned()),
            "{label}: initial selector",
        );

        retained.mutate_dom(mutate);
        assert_eq!(
            retained
                .style_session
                .styles()
                .computed_style(target, "width"),
            Some(after_width.to_owned()),
            "{label}: retained selector after mutation",
        );
        let retained_paint = retained.frame(200, 160).expect("retained final frame");

        let mut fresh_dom = ScriptedDom::from_serialized_document(initial);
        fresh_dom.drain_mutations(&mut Vec::new());
        // The mutation may create an earlier duplicate ID (the form blocker
        // case), so keep the identity of the same target from the initial DOM.
        let fresh_target = by_id(&fresh_dom, target_id);
        mutate(&mut fresh_dom);
        let mut fresh = LiveryDocument::new(
            fresh_dom,
            StyleSet::cambium(&[css]),
            Device::screen(200.0, 160.0),
        );
        let fresh_paint = fresh.frame(200, 160).expect("fresh final frame");
        assert_eq!(
            fresh
                .style_session
                .styles()
                .computed_style(fresh_target, "width"),
            Some(after_width.to_owned()),
            "{label}: fresh selector",
        );
        let rect = |document: &LiveryDocument<ScriptedDom>, node: NodeId| {
            document
                .layout
                .as_ref()
                .and_then(|layout| layout.fragments.get(node))
                .map(|fragment| (fragment.x, fragment.y, fragment.width, fragment.height))
                .expect("target fragment")
        };
        assert_eq!(
            rect(&retained, target),
            rect(&fresh, fresh_target),
            "{label}: geometry"
        );
        assert_eq!(
            format!("{:?}", retained_paint.commands()),
            format!("{:?}", fresh_paint.commands()),
            "{label}: paint",
        );
        assert_eq!(
            retained.content_height(0),
            fresh.content_height(0),
            "{label}: document extent",
        );
    }

    let radio_css = "html, body { margin:0; } input { display:block; height:24px; } input:invalid { width:40px; background:#f00; } input:valid { width:80px; background:#0f0; }";
    let form_css = "html, body { margin:0; } form { display:block; height:24px; } form:invalid { width:40px; background:#f00; } form:valid { width:80px; background:#0f0; }";
    compare(
        "former radio type",
        "<html><body><section><input id=first type=radio name=g checked></section><section><input id=peer type=radio name=g required></section></body></html>",
        radio_css,
        "peer",
        "80px",
        "40px",
        |dom| dom.set_attribute(by_id(dom, "first"), attr("type"), "text"),
    );
    compare(
        "external form association",
        "<html><body><form id=old></form><form id=new></form><input id=control form=old required></body></html>",
        form_css,
        "old",
        "40px",
        "80px",
        |dom| dom.set_attribute(by_id(dom, "control"), attr("form"), "new"),
    );
    compare(
        "earlier non-form ID blocker",
        "<html><body><div id=blocker></div><form id=target></form><input id=control form=target required></body></html>",
        form_css,
        "target",
        "40px",
        "80px",
        |dom| dom.set_attribute(by_id(dom, "blocker"), attr("id"), "target"),
    );
    compare(
        "removed candidate",
        "<html><body><form id=owner><input id=control required></form></body></html>",
        form_css,
        "owner",
        "40px",
        "80px",
        |dom| dom.remove(by_id(dom, "control")),
    );
    compare(
        "former and current fieldsets",
        "<html><body><fieldset id=from><input id=control required></fieldset><fieldset id=to></fieldset></body></html>",
        "html, body { margin:0; } fieldset { display:block; height:24px; } fieldset:invalid { width:40px; background:#f00; } fieldset:valid { width:80px; background:#0f0; }",
        "from",
        "40px",
        "80px",
        |dom| dom.append_child(by_id(dom, "to"), by_id(dom, "control")),
    );
    compare(
        "selected placeholder reparent",
        "<html><body><select id=select required><optgroup id=group><option id=empty value='' selected></option><option value=ok>ok</option></optgroup></select></body></html>",
        "html, body { margin:0; } select { display:block; height:24px; } select:invalid { width:40px; background:#f00; } select:valid { width:80px; background:#0f0; }",
        "select",
        "80px",
        "40px",
        |dom| {
            dom.insert_before(
                by_id(dom, "select"),
                by_id(dom, "empty"),
                Some(by_id(dom, "group")),
            )
        },
    );
    compare(
        "radio state",
        "<html><body><section><input id=first type=radio name=g></section><section><input id=peer type=radio name=g required></section></body></html>",
        radio_css,
        "peer",
        "40px",
        "80px",
        |dom| {
            assert!(dom.set_form_control_checked(by_id(dom, "first"), true));
        },
    );
    compare(
        "interaction state",
        "<html><body><form id=owner><input id=control required></form></body></html>",
        "html, body { margin:0; } input { display:block; height:24px; width:80px; background:#0f0; } input:user-invalid { width:40px; background:#f00; }",
        "control",
        "80px",
        "40px",
        |dom| dom.mark_form_submission_user_validity(by_id(dom, "owner")),
    );
    compare(
        "custom validity",
        "<html><body><form id=owner><input id=control value=ok></form></body></html>",
        form_css,
        "owner",
        "80px",
        "40px",
        |dom| {
            assert!(dom.set_custom_validity(by_id(dom, "control"), "bad"));
        },
    );
}

#[test]
fn radio_state_and_interaction_or_custom_validity_have_distinct_group_facts() {
    use crate::invalidation::{MutationDependency, for_each_mutation_dependency};

    let dom = ScriptedDom::from_serialized_document(
        "<html><body><form id=owner><input id=radio type=radio name=group required></form></body></html>",
    );
    let radio = by_id(&dom, "radio");
    let form = by_id(&dom, "owner");
    for (mutation, widens_group) in [
        (DomMutation::FormControlStateChanged { node: radio }, true),
        (
            DomMutation::FormControlInteractionStateChanged { node: radio },
            false,
        ),
        (
            DomMutation::FormControlCustomValidityChanged { node: radio },
            false,
        ),
    ] {
        let mut direct = false;
        let mut form_owner = false;
        let mut group_tree = false;
        for_each_mutation_dependency(&dom, &mutation, |fact| match fact {
            MutationDependency::Element(node) => direct |= node == radio,
            MutationDependency::SemanticOwner(node) => form_owner |= node == form,
            MutationDependency::Tree(_) => group_tree = true,
            MutationDependency::Structure { .. } | MutationDependency::Removed(_) => {},
        });
        assert!(direct, "radio itself needs its changed selector or style");
        assert!(form_owner, "the form aggregates its control's validity");
        assert_eq!(group_tree, widens_group, "{mutation:?}");
    }
}

#[test]
fn text_inside_an_inline_block_has_caret_hit_and_selection_geometry() {
    let (document, atom, source) = inline_atom_document("inline-block");
    let layout = document.layout.as_ref().expect("completed frame");
    let atom_fragment = layout.fragments.get(atom).expect("atom fragment");
    let (atom_x, atom_width) = (atom_fragment.x, atom_fragment.width);
    let caret = document
        .caret_rect(source, 0)
        .expect("a caret at the start of the inline-block's text");
    assert!(
        caret.x >= atom_x - 0.5 && caret.x <= atom_x + atom_width,
        "the caret at {} sits inside the atom's {}..{}",
        caret.x,
        atom_x,
        atom_x + atom_width,
    );
    // Mid-word, clear of the boundary the atom shares with `before `.
    let inside = document
        .caret_rect(source, 3)
        .expect("a caret inside the word");
    assert_eq!(
        document.text_position_at_point(inside.x, inside.y + inside.height * 0.5),
        Some((source, 3)),
    );
    let selection = layout
        .fragments
        .text_selection(TextRange {
            anchor_node: source,
            anchor_offset: 0,
            focus_node: source,
            focus_offset: 6,
        })
        .expect("a selection inside the inline-block");
    assert!(!selection.rects.is_empty());
}

#[test]
fn text_inside_an_inline_block_paints_once() {
    let (mut document, _, _) = inline_atom_document("inline-block");
    let runs = painted_runs(&mut document);
    let inside = "inside text".len();
    assert_eq!(
        runs.iter().filter(|glyphs| **glyphs == inside).count(),
        1,
        "the atom's text is one run of {inside} glyphs: {runs:?}",
    );
}

#[test]
fn an_inline_block_paints_its_border_once_around_its_box() {
    let mut dom = ScriptedDom::from_serialized_document(concat!(
        "<html><body><div><div id=atom><span>A heading</span>\n\n",
        "A paragraph long enough to wrap onto more than one line in the box.\n\n",
        "<span>Another heading</span></div></div></body></html>",
    ));
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; } \
             #atom { display: inline-block; width: 200px; white-space: pre-wrap; \
               padding: 8px; border: 1px solid black; background: #eef; }"]),
        Device::screen(400.0, 300.0),
    );
    let borders: Vec<_> = document
        .frame(400, 300)
        .expect("frame")
        .commands()
        .iter()
        .filter_map(|command| match command {
            paint_list_api::PaintCmd::DrawBorder(border) => Some(border.placement.bounds),
            _ => None,
        })
        .collect();
    let atom = by_id(document.dom(), "atom");
    let layout = document.layout.as_ref().expect("completed frame");
    let fragment = layout.fragments.get(atom).expect("atom fragment");
    assert_eq!(
        borders.len(),
        1,
        "one border, not one per line: {borders:?}"
    );
    assert_eq!(borders[0].height(), fragment.height, "around the whole box");
}

/// A popover's anchor in a wrapping toolbar: an absolute panel and a fixed
/// dismiss layer inside it must not widen it, or it takes a line of its own.
#[test]
fn positioned_children_do_not_widen_a_flex_item() {
    let anchor_width = |inner: &str| {
        let html = format!(
            "<html><body><div id=row><button>Site</button><div id=anchor>{inner}</div>\
             <button>Save</button></div></body></html>"
        );
        let mut dom = ScriptedDom::from_serialized_document(&html);
        let mut initial_mutations = Vec::new();
        dom.drain_mutations(&mut initial_mutations);
        let mut document = LiveryDocument::new(
            dom,
            StyleSet::cambium(&["html, body { margin: 0; } \
                 #row { display: flex; flex-wrap: wrap; gap: 8px; width: 1000px; } \
                 #anchor { position: relative; } \
                 #layer { position: fixed; left: 0px; top: 0px; right: 0px; bottom: 0px; } \
                 #panel { position: absolute; left: 0px; top: 100%; width: 582px; }"]),
            Device::screen(1100.0, 400.0),
        );
        document.frame(1100, 400).expect("frame");
        let anchor = by_id(document.dom(), "anchor");
        let layout = document.layout.as_ref().expect("completed frame");
        let fragment = layout.fragments.get(anchor).expect("anchor fragment");
        (fragment.width, fragment.y)
    };
    let (alone, _) = anchor_width("<button>Open</button>");
    let (with_both, y) =
        anchor_width("<button>Open</button><div id=layer></div><div id=panel>Panel</div>");
    assert_eq!(with_both, alone, "the button alone sizes the anchor");
    assert_eq!(y, 0.0, "and it stays on the toolbar's first line");
}

/// Buttons size by their border box, as in Chromium's html.css and Firefox's
/// forms.css: a declared size includes the UA padding, and an auto-sized
/// button still pads its label.
#[test]
fn a_buttons_declared_size_includes_its_padding() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><button id=sized>Save</button><button id=padded>Save</button>\
         <button id=bare>Save</button></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; } \
             #sized { display: block; width: 120px; height: 40px; } \
             #bare { padding: 0; }"]),
        Device::screen(400.0, 200.0),
    );
    document.frame(400, 200).expect("frame");
    let layout = document.layout.as_ref().expect("completed frame");
    let size = |id| {
        let fragment = layout
            .fragments
            .get(by_id(document.dom(), id))
            .expect("fragment");
        (fragment.width, fragment.height)
    };
    assert_eq!(
        size("sized"),
        (120.0, 40.0),
        "padding inside the declared size"
    );
    let ((padded_w, padded_h), (bare_w, bare_h)) = (size("padded"), size("bare"));
    assert!(
        (padded_w - bare_w - 12.0).abs() < 0.01,
        "{padded_w} vs {bare_w}"
    );
    assert!(
        (padded_h - bare_h - 2.0).abs() < 0.01,
        "{padded_h} vs {bare_h}"
    );
}
#[test]
fn a_percentage_top_inset_takes_the_containing_blocks_height() {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=anchor><span>trigger</span><div id=panel>panel</div></div></body></html>",
    );
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["html, body { margin: 0; } \
             #anchor { position: relative; width: 120px; height: 24px; } \
             #panel { position: absolute; top: 100%; left: 0px; }"]),
        Device::screen(400.0, 200.0),
    );
    document.frame(400, 200).expect("frame");
    let anchor = by_id(document.dom(), "anchor");
    let panel = by_id(document.dom(), "panel");
    let layout = document.layout.as_ref().expect("completed frame");
    let anchor = layout.fragments.get(anchor).expect("anchor fragment");
    let panel = layout.fragments.get(panel).expect("panel fragment");
    assert_eq!(panel.y, anchor.y + 24.0, "100% of the anchor's 24px height");
    assert_eq!(panel.x, anchor.x);
}

/// Lay `body` out under `sheet` in a `width` x 400 viewport and return the
/// border box of each element named in `ids`, as (x, y, width, height).
fn atomic_rects(body: &str, sheet: &str, width: f32, ids: &[&str]) -> Vec<(f32, f32, f32, f32)> {
    let mut dom =
        ScriptedDom::from_serialized_document(&format!("<html><body>{body}</body></html>"));
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let sheet = format!("html, body {{ margin: 0; }} {sheet}");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[sheet.as_str()]),
        Device::screen(width, 400.0),
    );
    document.frame(width as u32, 400).expect("frame");
    let layout = document.layout.as_ref().expect("completed frame");
    ids.iter()
        .map(|id| {
            let fragment = layout
                .fragments
                .get(by_id(document.dom(), id))
                .unwrap_or_else(|| panic!("#{id} has a fragment"));
            (fragment.x, fragment.y, fragment.width, fragment.height)
        })
        .collect()
}

#[track_caller]
fn assert_near(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= 0.5,
        "{what}: expected {expected}, got {actual}",
    );
}

/// Ordinary inline ancestors are not sizing containers for an atomic child.
#[test]
fn a_margined_atom_inside_a_plain_inline_uses_the_enclosing_block() {
    for wrapper in ["span", "a href='#'"] {
        let tag = wrapper.split_ascii_whitespace().next().unwrap();
        let before = crate::layout::basis_passes();
        let rects = atomic_rects(
            &format!(
                "<div style='width:200px'><{wrapper}><span id=atom \
                 style='display:inline-block;margin:0 2px'>this is an </span>\
                 <dfn>example</dfn></{tag}></div>"
            ),
            "",
            800.0,
            &["atom"],
        );
        assert!(rects[0].2 < 196.0, "the short atom fits its column");
        assert_eq!(
            crate::layout::basis_passes(),
            before,
            "a fitting atom does not resolve against its inline wrapper"
        );
    }
}

#[test]
fn replaced_atoms_inside_inline_wrappers_keep_their_natural_size() {
    for display in ["inline", "inline-block"] {
        let rects = atomic_rects(
            &format!(
                "<span><canvas id=atom width=80 height=30 \
                 style='display:{display}'></canvas></span>"
            ),
            "",
            800.0,
            &["atom"],
        );
        assert_near(rects[0].2, 80.0, "the canvas's natural width");
        assert_near(rects[0].3, 30.0, "the canvas's natural height");
    }
}

#[test]
fn a_percentage_atom_looks_through_nested_positioned_inlines() {
    let rects = atomic_rects(
        "<div style='width:200px'><a href='#' style='position:relative'>prefix\
         <span><span id=atom style='display:inline-block;width:50%;height:10px'>\
         x</span></span>suffix</a></div>",
        "",
        800.0,
        &["atom"],
    );
    assert_near(rects[0].2, 100.0, "half the block's 200px content width");
}

/// Buckram K7: an atomic inline box's percentage width resolves against its
/// containing block, not the viewport the atomic pre-pass starts from.
#[test]
fn a_percentage_width_on_an_atomic_inline_takes_its_containing_block() {
    for (what, child) in [
        (
            "an inline-block",
            "<div id=atom style=\"display:inline-block; width:100%\">x</div>",
        ),
        (
            "a border-box inline-block",
            "<div id=atom style=\"display:inline-block; width:100%; box-sizing:border-box; \
             padding:16px; border:1px solid\">x</div>",
        ),
        (
            "a textarea",
            "<textarea id=atom style=\"width:100%; box-sizing:border-box\"></textarea>",
        ),
    ] {
        let rects = atomic_rects(
            &format!("<div id=column style=\"width:500px\">{child}</div>"),
            "",
            1100.0,
            &["atom"],
        );
        assert_near(rects[0].2, 500.0, what);
    }
}

/// Percentage padding resolves against the containing block's inline size on
/// all four sides.
#[test]
fn percentage_padding_on_an_inline_block_takes_the_containing_width() {
    let rects = atomic_rects(
        "<div style=\"width:500px\"><div id=atom style=\"display:inline-block; \
         padding:10%\"><div id=inner style=\"width:20px; height:20px\"></div></div></div>",
        "",
        1100.0,
        &["atom", "inner"],
    );
    let (atom, inner) = (rects[0], rects[1]);
    assert_near(inner.0 - atom.0, 50.0, "left padding");
    assert_near(inner.1 - atom.1, 50.0, "top padding");
    assert_near(atom.2, 120.0, "width with left and right padding");
    assert_near(atom.3, 120.0, "height with top and bottom padding");
}

/// A shrink-to-fit inline-block wraps at its column, not the viewport.
#[test]
fn an_auto_inline_block_wraps_within_its_column() {
    let rects = atomic_rects(
        "<div style=\"width:300px\"><div id=atom style=\"display:inline-block\">A paragraph \
         long enough that it wraps across several lines of a three hundred pixel column \
         but would sit on one line of the viewport.</div></div>",
        "",
        1100.0,
        &["atom"],
    );
    assert!(
        rects[0].2 <= 300.5,
        "the inline-block is {} wide",
        rects[0].2
    );
    assert!(rects[0].3 > 40.0, "and wraps: {} tall", rects[0].3);
}

/// A containing block wider than the viewport lets a shrink-to-fit
/// inline-block reach its max-content width.
#[test]
fn an_inline_block_in_a_block_wider_than_the_viewport_reaches_its_max_content() {
    let words = "wide ".repeat(60);
    let rects = atomic_rects(
        &format!(
            "<div style=\"width:2000px\"><div id=atom style=\"display:inline-block\">{words}\
             </div></div>"
        ),
        "",
        1100.0,
        &["atom"],
    );
    assert!(
        rects[0].2 > 1100.5,
        "the inline-block is {} wide, not clamped to the viewport",
        rects[0].2
    );
}

/// CSS Sizing 3 section 5.2.1: a float sized from a `width:50%` inline-block
/// takes the inline-block's contribution with the percentage as `auto`; the
/// percentage then resolves against the float, which is not re-resolved.
#[test]
fn a_float_keeps_the_contribution_of_its_percentage_inline_block() {
    let rects = atomic_rects(
        "<div id=float style=\"float:left\"><div id=atom style=\"display:inline-block; \
         width:50%\"><div style=\"width:300px; height:10px\"></div></div></div>",
        "",
        1100.0,
        &["float", "atom"],
    );
    assert_near(rects[0].2, 300.0, "the float");
    assert_near(rects[1].2, 150.0, "the inline-block, half the float");
}

/// An auto inline-block holding a 200px line and a `width:50%` child settles
/// at 200 with a 100px child, and needs no basis pass.
#[test]
fn a_percentage_child_of_an_auto_inline_block_settles_in_one_pass() {
    let before = crate::layout::basis_passes();
    let rects = atomic_rects(
        "<div style=\"width:600px\"><div id=outer style=\"display:inline-block\">\
         <div style=\"width:200px; height:10px\"></div>\
         <div id=child style=\"width:50%; height:10px\"></div></div></div>",
        "",
        1100.0,
        &["outer", "child"],
    );
    assert_near(rects[0].2, 200.0, "the inline-block");
    assert_near(rects[1].2, 100.0, "its percentage child");
    assert_eq!(crate::layout::basis_passes(), before, "one settle");
}

/// An atom inside a flex item and one inside a table cell resolve against
/// that item and that cell.
#[test]
fn atoms_in_a_flex_item_and_a_table_cell_take_their_own_block() {
    let rects = atomic_rects(
        "<div style=\"display:flex\"><div id=item style=\"width:300px\"><span id=in-item \
         style=\"display:inline-block; width:100%\">x</span></div></div>\
         <table style=\"border-spacing:0\"><tr><td id=cell style=\"width:250px; padding:0\">\
         <span id=in-cell style=\"display:inline-block; width:100%\">x</span></td></tr></table>",
        "",
        1100.0,
        &["item", "in-item", "cell", "in-cell"],
    );
    assert_near(rects[1].2, rects[0].2, "the flex item's atom");
    assert_near(rects[3].2, rects[2].2, "the table cell's atom");
}

/// Atoms that fit their block already stand after the contribution pass: a row
/// of short buttons takes no basis pass.
#[test]
fn a_row_of_fitting_buttons_needs_no_basis_pass() {
    let before = crate::layout::basis_passes();
    atomic_rects(
        "<div id=row style=\"width:800px\"><button>Site</button> <button>New</button> \
         <button>Open</button> <button>Save</button></div>",
        "",
        1100.0,
        &["row"],
    );
    assert_eq!(crate::layout::basis_passes(), before);
}

/// CSS 2.1 section 10.5: an atom's percentage height resolves against a
/// definite containing height and computes to `auto` against an auto one, so
/// the basis wrapper must not make an auto height definite.
#[test]
fn a_percentage_height_on_an_atom_needs_a_definite_containing_height() {
    let atom = "<div id=atom style=\"display:inline-block; height:50%\">text</div>";
    let auto = atomic_rects(
        &format!("<div style=\"width:500px\">{atom}</div>"),
        "",
        1100.0,
        &["atom"],
    );
    let definite = atomic_rects(
        &format!("<div style=\"width:500px; height:200px\">{atom}</div>"),
        "",
        1100.0,
        &["atom"],
    );
    assert!(
        auto[0].3 < 30.0,
        "content height in an auto-height block, not {}",
        auto[0].3
    );
    assert_near(definite[0].3, 100.0, "half of a 200px block");
}

/// How many glyphs the frame paints for `body` under `sheet`.
fn painted_glyph_count(body: &str, sheet: &str) -> usize {
    let mut dom =
        ScriptedDom::from_serialized_document(&format!("<html><body>{body}</body></html>"));
    let mut initial_mutations = Vec::new();
    dom.drain_mutations(&mut initial_mutations);
    let sheet = format!("html, body {{ margin: 0; }} {sheet}");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[sheet.as_str()]),
        Device::screen(400.0, 120.0),
    );
    document
        .frame(400, 120)
        .expect("frame")
        .commands()
        .iter()
        .map(|command| match command {
            paint_list_api::PaintCmd::DrawText(run) => run.glyphs.len(),
            _ => 0,
        })
        .sum()
}

/// A span blockified as a flex or grid item, a float or an absolutely
/// positioned box roots its own inline formatting context, so it is not the
/// inline owner of its text. Its text paints when it also starts a stacking
/// context, as it does without one.
#[test]
fn a_blockified_span_that_starts_a_stacking_context_paints_its_text() {
    let body = "<div id=row><span>one</span><span id=item>two <b>three</b></span>\
                <span>four</span></div>";
    for (row, item) in [
        ("display: flex", ""),
        ("display: grid; grid-template-columns: auto auto auto", ""),
        ("position: relative", "position: absolute; left: 200px"),
        ("", "float: left"),
        ("", ""),
    ] {
        let sheet = |stacking: &str| format!("#row {{ {row} }} #item {{ {item}; {stacking} }}");
        let plain = painted_glyph_count(body, &sheet(""));
        for stacking in ["opacity: 0.6", "position: relative; z-index: 1"] {
            // An absolutely positioned item keeps its own position.
            let stacking = if item.contains("absolute") {
                stacking.replace("position: relative;", "")
            } else {
                stacking.to_owned()
            };
            assert_eq!(
                painted_glyph_count(body, &sheet(&stacking)),
                plain,
                "#row {{ {row} }} #item {{ {item}; {stacking} }}",
            );
        }
    }
}

/// CSS 2.1 section 9.4.2: a line box that ends in a preserved newline or a
/// forced break has height even when it holds nothing else, and the empty
/// line after a trailing break has none.
#[test]
fn a_line_ending_in_a_break_has_height_even_when_empty() {
    let pre = |text: &str| format!("<div id=block style=\"white-space:pre-wrap\">{text}</div>");
    for (body, expected) in [
        (pre("\n"), 20.0),
        (pre("\na"), 40.0),
        (pre("a\n\n"), 40.0),
        (pre("a\n\nb"), 60.0),
        (pre("a\n"), 20.0),
        ("<div id=block><br></div>".to_owned(), 20.0),
        ("<div id=block>a<br><br></div>".to_owned(), 40.0),
        (
            "<div id=block style=\"white-space:pre-wrap\">\
             <span style=\"line-height:40px\">\na</span></div>"
                .to_owned(),
            80.0,
        ),
    ] {
        let block = atomic_rects(
            &body,
            "body { font-size: 16px; line-height: 20px; }",
            400.0,
            &["block"],
        );
        assert_near(block[0].3, expected, &format!("the height of {body:?}"));
    }
}

#[test]
fn generic_font_ledger_survives_rebuild_and_invalid_batch_is_atomic() {
    let bytes = include_bytes!("../../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec();
    let dom =
        ScriptedDom::from_serialized_document("<html><body><p>Real generic text</p></body></html>");
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&["p { font:16px sans-serif; }"]),
        Device::screen(300.0, 100.0),
    );
    document
        .replace_generic_font_resources([("sans-serif".into(), bytes.clone())])
        .unwrap();
    let glyph_fonts = |list: &LiveryPaintList| {
        assert!(list.commands().iter().any(
            |op| matches!(op, paint_list_api::PaintCmd::DrawText(run) if !run.glyphs.is_empty())
        ));
        assert!(
            list.fonts()
                .iter()
                .any(|face| face.data.as_slice() == bytes)
        );
    };
    glyph_fonts(&document.frame(300, 100).unwrap());
    document.set_font_resource("unrelated-face", bytes.clone()); // actual text-context rebuild
    glyph_fonts(&document.frame(280, 120).unwrap());
    let accepted = document.generic_font_sources.clone();
    assert_eq!(
        document.replace_generic_font_resources([
            ("serif".into(), bytes.clone()),
            ("sans-serif".into(), vec![0])
        ]),
        Err(crate::GenericFontError::InvalidFont)
    );
    assert_eq!(document.generic_font_sources, accepted);
    glyph_fonts(&document.frame(300, 100).unwrap());
    document
        .replace_generic_font_resources([("sans-serif".into(), bytes.clone())])
        .unwrap();
    glyph_fonts(&document.frame(300, 100).unwrap());
}

/// A keyed list of flex rows, each leading with text beside a span. Row 50 is at y=1000, so a
/// retained text frame left at the local origin paints elsewhere than a fresh
/// layout of the same final document.
fn flex_row_list(rows: usize, changed: Option<usize>) -> String {
    let mut html = String::from("<html><body><div id=list>");
    for row in 0..rows {
        let label = if changed == Some(row) {
            "changed".to_owned()
        } else {
            format!("label {row}")
        };
        html.push_str(&format!(
            "<div id=row{row} class=row>{label}<span>tail</span></div>"
        ));
    }
    html.push_str("</div></body></html>");
    html
}

fn assert_retained_text_edit_paints_like_fresh(rows: usize, row: usize) {
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             .row { display: flex; width: 300px; height: 20px; } \
             .row span { width: 100px; height: 20px; margin-left: 100px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(&flex_row_list(rows, None));
    dom.drain_mutations(&mut Vec::new());
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(300.0, 400.0));
    retained.frame(300, 400).expect("initial retained frame");
    let local_generation = retained.retained_root_relayout_generation;

    let before = retained.text_system().shaping_stats();
    retained.mutate_dom(|dom| {
        let row = by_id(dom, &format!("row{row}"));
        let text = dom.dom_children(row).next().expect("row text");
        dom.set_text(text, "changed");
    });
    let retained_commands = format!(
        "{:?}",
        retained.frame(300, 400).expect("retained frame").commands()
    );
    let after = retained.text_system().shaping_stats();
    println!(
        "retained edit rows={rows}: ready={} late={}",
        (after.unique_jobs - before.unique_jobs) - (after.late_misses - before.late_misses),
        after.late_misses - before.late_misses
    );
    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the text edit takes the selected-root formatter",
    );

    let mut fresh_dom = ScriptedDom::from_serialized_document(&flex_row_list(rows, Some(row)));
    fresh_dom.drain_mutations(&mut Vec::new());
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(300.0, 400.0));
    let mut options = fresh.text_system().shaping_options();
    options.retained_entries = 0;
    options.retained_text_bytes = 0;
    fresh.set_text_shaping_options(options);
    let fresh_paint = fresh.frame(300, 400).expect("fresh final frame");
    assert_eq!(
        retained_commands,
        format!("{:?}", fresh_paint.commands()),
        "retained text must paint where a fresh layout paints it",
    );
}

#[test]
fn retained_text_edit_in_a_keyed_flex_row_list_paints_like_fresh_layout() {
    assert_retained_text_edit_paints_like_fresh(100, 50);
}

#[test]
fn retained_text_edit_in_a_thousand_flex_rows_paints_like_fresh_layout() {
    assert_retained_text_edit_paints_like_fresh(1000, 500);
}

/// Text under a block container is not itself a formatting root, so the
/// selected-root formatter promotes it to the nearest admitted ancestor.
#[test]
fn retained_text_edit_under_a_block_cell_promotes_and_paints_like_fresh_layout() {
    let html = |changed: bool| {
        let mut html = String::from("<html><body><div id=list>");
        for row in 0..100 {
            let label = if changed && row == 50 {
                "changed".to_owned()
            } else {
                format!("label {row}")
            };
            html.push_str(&format!(
                "<div class=row><div id=cell{row}>{label}</div><div>tail</div></div>"
            ));
        }
        html.push_str("</div></body></html>");
        html
    };
    let styles = || {
        StyleSet::cambium(&["html, body { margin: 0; padding: 0; } \
             .row { display: flex; width: 300px; height: 20px; } \
             .row div { width: 100px; height: 20px; }"])
    };
    let mut dom = ScriptedDom::from_serialized_document(&html(false));
    dom.drain_mutations(&mut Vec::new());
    let mut retained = LiveryDocument::new(dom, styles(), Device::screen(300.0, 400.0));
    retained.frame(300, 400).expect("initial retained frame");
    let local_generation = retained.retained_root_relayout_generation;
    retained.mutate_dom(|dom| {
        let cell = by_id(dom, "cell50");
        let text = dom.dom_children(cell).next().expect("cell text");
        dom.set_text(text, "changed");
    });
    let retained_paint = retained.frame(300, 400).expect("retained frame");
    assert_eq!(
        retained.retained_root_relayout_generation,
        local_generation + 1,
        "the block-cell text edit promotes to an admitted ancestor",
    );
    let mut fresh_dom = ScriptedDom::from_serialized_document(&html(true));
    fresh_dom.drain_mutations(&mut Vec::new());
    let mut fresh = LiveryDocument::new(fresh_dom, styles(), Device::screen(300.0, 400.0));
    let fresh_paint = fresh.frame(300, 400).expect("fresh final frame");
    assert_eq!(
        format!("{:?}", retained_paint.commands()),
        format!("{:?}", fresh_paint.commands()),
    );
}

#[test]
fn password_caret_projection_matches_masked_glyphs_and_hit_testing() {
    for direction in ["ltr", "rtl"] {
        for (value, boundaries, mask) in [
            ("abcd", vec![0, 1, 2, 3, 4], "••••"),
            ("é😀a", vec![0, 2, 6, 7], "•••"),
            ("e\u{0301}👩‍👩‍👧‍👦🇺🇸", vec![0, 3, 28, 36], "•••"),
        ] {
            let mut dom = ScriptedDom::from_serialized_document(
                "<html><body><input id=secret type=password><input id=reference></body></html>",
            );
            let secret = by_id(&dom, "secret");
            let reference = by_id(&dom, "reference");
            for (node, text) in [(secret, value), (reference, mask)] {
                let mut state = dom.form_control_state(node).unwrap();
                state.value = text.into();
                state.dirty_value = true;
                assert!(dom.set_form_control_state(node, state));
            }
            let mut document = form_control_paint_document(
                dom,
                &format!(
                    "html,body {{ margin:0 }} input {{ display:block; width:240px; height:28px; direction:{direction} }}"
                ),
                400.0,
                120.0,
            );
            document.frame(400, 120).unwrap();
            for (index, byte) in boundaries.iter().copied().enumerate() {
                let expected = document
                    .caret_rect(reference, index * '•'.len_utf8())
                    .unwrap();
                let actual = document.caret_rect(secret, byte).unwrap();
                assert!(
                    (actual.x - expected.x).abs() < 0.01,
                    "password boundary {index}: source byte {byte} must reach its masked glyph edge"
                );
                assert_eq!(
                    document.text_position_at_point(expected.x, actual.y + actual.height * 0.5),
                    Some((secret, byte)),
                    "pointer hits return editing bytes, not mask bytes"
                );
            }
            let selected = document
                .selection_for_range(TextRange {
                    anchor_node: secret,
                    anchor_offset: 0,
                    focus_node: secret,
                    focus_offset: value.len(),
                })
                .unwrap();
            assert_eq!(
                selected.text, mask,
                "retained selection must contain only the mask"
            );
            let expected = document
                .selection_for_range(TextRange {
                    anchor_node: reference,
                    anchor_offset: 0,
                    focus_node: reference,
                    focus_offset: mask.len(),
                })
                .unwrap();
            assert!((selected.rects[0].width - expected.rects[0].width).abs() < 0.01);
            assert_eq!(selected.range.focus_offset, value.len());
            assert!(
                !format!(
                    "{:?}",
                    document
                        .layout
                        .as_ref()
                        .unwrap()
                        .fragments
                        .text_frame()
                        .unwrap()
                )
                .contains(value)
            );
        }
    }
}

#[test]
fn password_caret_projection_refreshes_same_mask_and_covers_partial_graphemes() {
    let dom = ScriptedDom::from_serialized_document(
        "<html><body><input id=secret type=password value=abc></body></html>",
    );
    let secret = by_id(&dom, "secret");
    let mut document = form_control_paint_document(
        dom,
        "html,body { margin:0 } input { display:block; width:240px; height:28px }",
        400.0,
        120.0,
    );
    document.frame(400, 120).unwrap();
    let end = document.caret_rect(secret, 3).unwrap();
    let value = "e\u{0301}😀z";
    document.mutate_dom(|dom| {
        let mut state = dom.form_control_state(secret).unwrap();
        state.value = value.into();
        state.dirty_value = true;
        assert!(dom.set_form_control_state(secret, state));
    });
    document.frame(400, 120).unwrap();
    let refreshed = document.caret_rect(secret, value.len()).unwrap();
    assert!(
        (end.x - refreshed.x).abs() < 0.01,
        "unchanged mask retains its shaped width"
    );
    assert_eq!(
        document.text_position_at_point(refreshed.x, refreshed.y + refreshed.height * 0.5),
        Some((secret, value.len())),
        "same-mask edits must refresh the inverse offset map"
    );
    let start = document.caret_rect(secret, 0).unwrap();
    for byte in [1, 2] {
        assert!(
            (document.caret_rect(secret, byte).unwrap().x - start.x).abs() < 0.01,
            "an interior source position stays at the leading masked edge"
        );
    }
    let partial = document
        .selection_for_range(TextRange {
            anchor_node: secret,
            anchor_offset: 1,
            focus_node: secret,
            focus_offset: 2,
        })
        .unwrap();
    assert_eq!(
        partial.text, "•",
        "a partial grapheme selection covers its whole masked glyph"
    );
    document.mutate_dom(|dom| {
        dom.set_attribute(secret, attr("type"), "text");
    });
    document.frame(400, 120).unwrap();
    let plain = document
        .selection_for_range(TextRange {
            anchor_node: secret,
            anchor_offset: 0,
            focus_node: secret,
            focus_offset: value.len(),
        })
        .unwrap();
    assert_eq!(
        plain.text, value,
        "changing type removes the password projection"
    );
}

#[test]
fn retained_geometry_dependent_text_edits_match_fresh_uncached() {
    for (name, inline) in [
        (
            "percentage",
            "<span id=edit style='padding-left:10%;margin-right:5%'>old text</span>",
        ),
        (
            "atomic",
            "<span id=edit style='display:inline-block;width:50%'>old text</span>",
        ),
        (
            "float",
            "<span style='float:left;width:30px;height:30px'></span><span id=edit>old text</span>",
        ),
        (
            "table",
            "<table style='display:inline-table'><tr><td><span id=edit>old text</span></td></tr></table>",
        ),
    ] {
        let root_style = if name == "percentage" {
            "display:flex;width:140px;height:40px"
        } else {
            "width:140px"
        };
        let html = |body: &str| {
            format!("<html><body><div style='{root_style}'>before {body} after</div></body></html>")
        };
        let initial = html(inline);
        let final_html = html(&inline.replace("old text", "new longer text"));
        let styles = || StyleSet::cambium(&["html, body { margin: 0; padding: 0; }"]);
        let mut retained = LiveryDocument::new(
            ScriptedDom::from_serialized_document(&initial),
            styles(),
            Device::screen(320.0, 240.0),
        );
        retained.frame(320, 240).unwrap();
        let before = retained.text_system().shaping_stats();
        let generation = retained.retained_root_relayout_generation;
        retained.mutate_dom(|dom| {
            let edit = by_id(dom, "edit");
            let text = dom.dom_children(edit).next().unwrap();
            dom.set_text(text, "new longer text");
        });
        let actual = format!("{:?}", retained.frame(320, 240).unwrap().commands());
        let after = retained.text_system().shaping_stats();
        if name == "percentage" {
            assert_eq!(retained.retained_root_relayout_generation, generation + 1);
        }
        let mut fresh = LiveryDocument::new(
            ScriptedDom::from_serialized_document(&final_html),
            styles(),
            Device::screen(320.0, 240.0),
        );
        let mut options = fresh.text_system().shaping_options();
        options.retained_entries = 0;
        options.retained_text_bytes = 0;
        fresh.set_text_shaping_options(options);
        let expected = format!("{:?}", fresh.frame(320, 240).unwrap().commands());
        assert_eq!(actual, expected, "{name}");
        println!(
            "retained {name}: selected_root={} ready={} late={}",
            retained.retained_root_relayout_generation - generation,
            (after.unique_jobs - before.unique_jobs) - (after.late_misses - before.late_misses),
            after.late_misses - before.late_misses
        );
    }
}

#[test]
fn shaping_benchmark_real_fixtures_are_ready_and_equivalent() {
    mod fixture {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/support/shaping_fixture.rs"
        ));
    }
    for case in ["small", "article"] {
        let html = fixture::html(case, 2048, fixture::paragraph(case));
        let css = fixture::css("Fixture");
        assert_eq!(
            css,
            "@font-face { font-family: 'Fixture'; src: url('fixture.ttf'); } body { font-family: 'Fixture'; margin: 0; } p { margin: 0 0 8px; }"
        );
        let dom = ScriptedDom::from_serialized_document(&html);
        let mut document = LiveryDocument::new(
            dom,
            StyleSet::cambium(&[&css]),
            Device::screen(800.0, 600.0),
        );
        document.set_font_resource(
            "fixture.ttf",
            include_bytes!("../../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec(),
        );
        crate::layout::FIXTURE_GATE.with(|c| c.set((0, 0, 0)));
        crate::text::READY_KEY_WORK.with(|c| c.set((0, 0, 0, 0)));
        document.frame(800, 600).expect("fixture frame");
        assert_eq!(
            crate::layout::FIXTURE_GATE.with(|c| c.get()),
            (2048, 2048, 2048),
            "{case}"
        );
        assert_eq!(
            crate::text::READY_KEY_WORK.with(|c| c.get().3),
            4096,
            "{case}: one eager plus one current key per group"
        );
    }
}

#[cfg(all(feature = "diagnostic-serial-batch", not(target_arch = "wasm32")))]
#[test]
fn diagnostic_deferred_fixture_constructs_one_key_per_group() {
    mod fixture {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/support/shaping_fixture.rs"
        ));
    }
    crate::diagnostic_serial_batch::select(true);
    for case in ["small", "article"] {
        let html = fixture::html(case, 2048, fixture::paragraph(case));
        let css = fixture::css("Fixture");
        assert_eq!(
            css,
            "@font-face { font-family: 'Fixture'; src: url('fixture.ttf'); } body { font-family: 'Fixture'; margin: 0; } p { margin: 0 0 8px; }"
        );
        let dom = ScriptedDom::from_serialized_document(&html);
        let mut document = LiveryDocument::new(
            dom,
            StyleSet::cambium(&[&css]),
            Device::screen(800.0, 600.0),
        );
        document.set_font_resource(
            "fixture.ttf",
            include_bytes!("../../../../tests/wpt/tests/fonts/Ahem.ttf").to_vec(),
        );
        crate::layout::FIXTURE_GATE.with(|c| c.set((0, 0, 0)));
        crate::text::READY_KEY_WORK.with(|c| c.set((0, 0, 0, 0)));
        document.frame(800, 600).expect("fixture frame");
        assert_eq!(
            crate::layout::FIXTURE_GATE.with(|c| c.get()),
            (0, 0, 0),
            "{case}"
        );
        assert_eq!(
            crate::text::READY_KEY_WORK.with(|c| c.get().3),
            2048,
            "{case}: one current key per group"
        );
    }
    crate::diagnostic_serial_batch::select(false);
}

#[test]
fn later_invalid_actual_group_rejects_before_context_updates() {
    let html = "<html><body><p>eligible one</p><p>fallback <span>inline</span></p><p>eligible three</p></body></html>";
    let mut document = LiveryDocument::new(
        ScriptedDom::from_serialized_document(html),
        StyleSet::cambium(&["p { margin: 0; }"]),
        Device::screen(800.0, 600.0),
    );
    crate::layout::FIXTURE_UPDATES.with(|c| c.set(0));
    crate::layout::FIXTURE_FAULT.with(|c| c.set(Some(4)));
    let error = document
        .frame(800, 600)
        .err()
        .expect("invalid physical job must reject frame");
    assert!(
        format!("{error:?}").contains("index: 4, kind: PassGeneration"),
        "{error:?}"
    );
    assert_eq!(crate::layout::FIXTURE_UPDATES.with(|c| c.get()), 0);
    let stats = document.text_system().shaping_stats();
    assert_eq!(
        (stats.batches, stats.unique_jobs, stats.cache_misses),
        (0, 0, 0)
    );
}

#[cfg(all(feature = "diagnostic-serial-batch", not(target_arch = "wasm32")))]
#[test]
fn diagnostic_deferred_late_failure_does_not_publish_document_frame() {
    let html = "<html><body><p>ready text first</p><p><span style='padding-left:10%'>deferred text second</span></p></body></html>";
    let mut document = LiveryDocument::new(
        ScriptedDom::from_serialized_document(html),
        StyleSet::cambium(&["p { margin: 0; }"]),
        Device::screen(800.0, 600.0),
    );
    let generation = document.generation();
    let layout_generation = document.layout_generation();
    crate::diagnostic_serial_batch::select(true);
    crate::text::LATE_FAULT.with(|f| f.set(1));
    let result = document.frame(800, 600);
    crate::diagnostic_serial_batch::select(false);
    let error = result.err().expect("late failure rejects the frame");
    assert!(
        format!("{error:?}").contains("late inline batch rejected"),
        "{error:?}"
    );
    assert!(!document.has_current_frame());
    assert!(document.cached.is_none());
    assert!(document.layout.is_none());
    assert_eq!(document.generation(), generation);
    assert_eq!(document.layout_generation(), layout_generation);
}

#[test]
fn late_batch_failure_does_not_publish_document_frame() {
    let html = "<html><body><p>ready text first</p><p><span style='padding-left:10%'>deferred text second</span></p></body></html>";
    let mut document = LiveryDocument::new(
        ScriptedDom::from_serialized_document(html),
        StyleSet::cambium(&["p { margin: 0; }"]),
        Device::screen(800.0, 600.0),
    );
    let generation = document.generation();
    let layout_generation = document.layout_generation();
    crate::text::LATE_FAULT.with(|f| f.set(1));
    let error = document
        .frame(800, 600)
        .err()
        .expect("late failure rejects the frame");
    assert!(
        format!("{error:?}").contains("late inline batch rejected"),
        "{error:?}"
    );
    assert!(!document.has_current_frame());
    assert!(document.cached.is_none());
    assert!(document.layout.is_none());
    assert_eq!(document.generation(), generation);
    assert_eq!(document.layout_generation(), layout_generation);
    let stats = document.text_system().shaping_stats();
    assert!(
        stats.batches > 0 && stats.cache_misses > 0 && stats.retained_entries > 0,
        "the earlier successful batch remains published in the shaping cache"
    );
}
