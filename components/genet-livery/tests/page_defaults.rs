// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{
    Color,
    ColorScheme::{Dark, Light},
    Device, LiveryDocument, NormalScheme, PageColors, PageDefaults, StyleSet,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};
use livery::{media::SystemPalette, values::SystemColor};
use netrender::vello_backends::{CpuSession, SparseResourceLimits};
use paint_list_render::translate_paint_list;

type Doc = LiveryDocument<ScriptedDom>;
fn pair() -> PageDefaults {
    PageDefaults {
        light: PageColors {
            paper: Color::srgb8(244, 239, 227, 1.),
            ink: Color::srgb8(35, 33, 28, 1.),
        },
        dark: PageColors {
            paper: Color::srgb8(22, 24, 28, 1.),
            ink: Color::srgb8(230, 227, 220, 1.),
        },
    }
}
fn doc(css: &str, attrs: &str) -> Doc {
    let mut dom = ScriptedDom::from_serialized_document(&format!(
        "<html><body {attrs}><div></div></body></html>"
    ));
    dom.drain_mutations(&mut Vec::new());
    let mut d = LiveryDocument::new(dom, StyleSet::cambium(&[css]), Device::screen(64., 64.));
    d.set_opaque_canvas(true);
    d.set_normal_scheme(NormalScheme::Light);
    d.set_preferred_color_scheme(Dark);
    assert!(d.set_page_defaults(Some(pair())));
    assert!(!d.set_page_defaults(Some(pair())));
    d
}
fn elem(d: &Doc, tag: &str) -> NodeId {
    fn find(dom: &ScriptedDom, id: NodeId, tag: &str) -> Option<NodeId> {
        if dom
            .element_name(id)
            .is_some_and(|q| q.local.as_str() == tag)
        {
            return Some(id);
        }
        dom.dom_children(id).find_map(|child| find(dom, child, tag))
    }
    find(d.dom(), d.dom().document(), tag).unwrap()
}
fn attr(name: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(name))
}
fn check(d: &mut Doc, eligible: bool, paper: [u8; 3], ink: &str) {
    let root = elem(d, "html");
    assert_eq!(d.computed_style(root, "color").as_deref(), Some(ink));
    assert_eq!(d.page_is_unstyled(), eligible);
    let scene = translate_paint_list(&d.frame(64, 64).unwrap()).unwrap();
    let mut cpu = CpuSession::new(SparseResourceLimits::default());
    let pixels = cpu.render(&scene).unwrap();
    let i = 4 * (32 * 64 + 32);
    assert_eq!(
        &pixels.data_as_u8_slice()[i..i + 4],
        &[paper[0], paper[1], paper[2], 255]
    );
    assert_eq!(d.page_is_unstyled(), eligible);
    assert_eq!(d.computed_style(root, "color").as_deref(), Some(ink));
}
const DARK: &str = "rgb(230, 227, 220)";
const BLACK: &str = "rgb(0, 0, 0)";

#[test]
fn both_pairs_follow_preference_and_explicit_schemes_override_it() {
    let mut d = doc("", "");
    check(&mut d, true, [22, 24, 28], DARK);
    d.set_preferred_color_scheme(Light);
    check(&mut d, true, [244, 239, 227], "rgb(35, 33, 28)");
    d.set_page_defaults(None);
    check(&mut d, false, [255; 3], BLACK);
    d.set_preferred_color_scheme(Dark);
    check(&mut d, false, [255; 3], BLACK);
    let mut d = doc("html {color-scheme:dark}", "");
    d.set_preferred_color_scheme(Light);
    check(&mut d, true, [22, 24, 28], DARK);
}

#[test]
fn any_matched_author_colour_or_hint_disables_both_overrides() {
    for (css, attrs) in [
        ("html{color:#333}", ""),
        ("", "bgcolor=#eee"),
        ("", "text=red"),
        ("", "style='background-image:url(x)'"),
        ("body{color:inherit}", ""),
        ("body { background:none }", ""),
        ("html{color:red} html{color:revert}", ""),
    ] {
        let mut d = doc(css, attrs);
        d.frame(64, 64).unwrap();
        assert!(!d.page_is_unstyled(), "{css} {attrs}");
    }
    check(
        &mut doc("body{background:#fff}", ""),
        false,
        [255; 3],
        BLACK,
    );
}

#[test]
fn a_live_body_colour_flip_recomputes_the_root_and_restores_the_pair() {
    let mut d = doc("", "");
    let body = elem(&d, "body");
    check(&mut d, true, [22, 24, 28], DARK);
    d.mutate_dom(|dom| dom.set_attribute(body, attr("style"), "background:white"));
    check(&mut d, false, [255; 3], BLACK);
    d.mutate_dom(|dom| dom.remove_attribute(body, attr("style")));
    check(&mut d, true, [22, 24, 28], DARK);
    d.mutate_dom(|dom| dom.set_attribute(body, attr("bgcolor"), "#eee"));
    check(&mut d, false, [238; 3], BLACK);
    d.mutate_dom(|dom| dom.remove_attribute(body, attr("bgcolor")));
    check(&mut d, true, [22, 24, 28], DARK);
    d.insert_author_rule(0, "body { color: inherit }", 0)
        .unwrap();
    check(&mut d, false, [255; 3], BLACK);
    d.delete_author_rule(0, 0).unwrap();
    check(&mut d, true, [22, 24, 28], DARK);
}

#[test]
fn replacing_the_first_body_retires_its_colour_even_when_its_id_is_dead() {
    let mut d = doc("", "text=red");
    check(&mut d, false, [255; 3], BLACK);
    let root = elem(&d, "html");
    let body = elem(&d, "body");
    d.mutate_dom(|dom| {
        dom.remove(body);
        let new = dom.create_element(QualName::new(
            None,
            Namespace::from("http://www.w3.org/1999/xhtml"),
            LocalName::from("body"),
        ));
        dom.append_child(root, new);
    });
    check(&mut d, true, [22, 24, 28], DARK);
}

#[test]
fn container_matches_reconsider_the_body_before_paint() {
    let mut d = doc(
        "html{container-type:inline-size} @container (width >= 50px) {body{background:white}}",
        "",
    );
    check(&mut d, false, [255; 3], BLACK);
    d.frame(32, 64).unwrap();
    assert!(d.page_is_unstyled());
    assert_eq!(
        d.computed_style(elem(&d, "html"), "color").as_deref(),
        Some(DARK)
    );
}

#[test]
fn known_limit_a_white_descendant_keeps_the_light_ink() {
    let mut d = doc(
        "body { margin:0 } div { width:100vw;height:100vh;background:white }",
        "",
    );
    check(&mut d, true, [255; 3], DARK);
    assert_eq!(
        d.computed_style(elem(&d, "div"), "color").as_deref(),
        Some(DARK)
    );
}

#[test]
fn links_and_controls_retain_their_scheme_values_and_clearing_restores_custom_canvas() {
    for (name, system) in [
        ("Field", SystemColor::Field),
        ("ButtonFace", SystemColor::ButtonFace),
        ("LinkText", SystemColor::LinkText),
        ("VisitedText", SystemColor::VisitedText),
        ("ActiveText", SystemColor::ActiveText),
    ] {
        let mut d = doc(&format!("div {{color:{name}}}"), "");
        let mut palette = SystemPalette::default();
        palette.set(Light, SystemColor::Canvas, Color::srgb8(5, 6, 7, 1.));
        d.set_system_palette(palette);
        check(&mut d, true, [22, 24, 28], DARK);
        let (r, g, b, _) = palette.get(Dark, system).to_srgb8().unwrap();
        assert_eq!(
            d.computed_style(elem(&d, "div"), "color").unwrap(),
            format!("rgb({r}, {g}, {b})")
        );
        d.set_page_defaults(None);
        check(&mut d, false, [5, 6, 7], BLACK);
    }
}

#[test]
fn mismatched_backplate_is_below_translucent_paint_and_inside_the_child_viewport() {
    let mut parent = LiveryDocument::new(
        ScriptedDom::from_serialized_document("<body><iframe></iframe></body>"),
        StyleSet::cambium(&[
            "body{margin:0;background:red} iframe{width:40px;height:40px;display:block;border:0}",
        ]),
        Device::screen(64., 64.),
    );
    let mut cpu = CpuSession::new(SparseResourceLimits::default());
    for (scheme, paint, expected) in [
        ("dark", "rgba(0,128,0,0.5)", [9u8, 73, 9, 255]),
        ("dark", "transparent", [18, 18, 18, 255]),
        ("dark", "lime", [0, 255, 0, 255]),
        ("light", "transparent", [255, 0, 0, 255]),
    ] {
        let mut child = LiveryDocument::new(
            ScriptedDom::from_serialized_document("<body><div></div></body>"),
            StyleSet::cambium(&[&format!(
                "html{{color-scheme:{scheme};background:{paint}}}div{{height:170px}}"
            )]),
            Device::screen(40., 40.),
        );
        for scrolled in [false, true] {
            let mut list = parent.frame(64, 64).unwrap();
            let slot = list.frame_slots()[0];
            child.apply_frame_slot(&slot);
            if scrolled {
                assert!(child.scroll_by(0., 18.));
            }
            let child_list = child.frame(40, 40).unwrap();
            let mut commands = Some(list.absorb_child_frame(&slot, &child_list));
            list.splice_frame_slots(|_| commands.take());
            let scene = translate_paint_list(&list).unwrap();
            let raster = cpu.render(&scene).unwrap();
            let pixels = raster.data_as_u8_slice();
            for y in [1, 38] {
                let i = (64 * y + 3) * 4;
                let got = &pixels[i..i + 4];
                assert!(
                    got.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                    "{scheme} {paint} {scrolled}: {got:?}"
                );
                assert_eq!(&pixels[i + 4 * 42..i + 4 * 43], &[255, 0, 0, 255]);
            }
        }
    }
}
