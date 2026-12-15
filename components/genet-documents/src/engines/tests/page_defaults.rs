// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use genet_livery::{Color, ColorScheme, NormalScheme, PageColors, PageDefaults};

fn pair() -> PageDefaults {
    PageDefaults {
        light: PageColors {
            paper: Color::srgb8(211, 210, 209, 1.),
            ink: Color::srgb8(10, 12, 14, 1.),
        },
        dark: PageColors {
            paper: Color::srgb8(14, 12, 10, 1.),
            ink: Color::srgb8(211, 210, 209, 1.),
        },
    }
}
fn has(scene: &Scene, rgb: [u8; 3]) -> bool {
    scene
        .ops
        .iter()
        .filter_map(|op| scene_rect_color_and_bounds(scene, op))
        .any(|(color, _)| {
            color[3] == 1. && [0, 1, 2].map(|i| (color[i] * 255.).round() as u8) == rgb
        })
}

#[test]
fn live_setters_retire_exactly_the_changed_document_frames() {
    let mut boxed = spawn_site("https://example.test/index.html", Some("<body>ink</body>"));
    let s = livery(&mut boxed);
    assert_eq!(s.page_defaults(), None);
    assert_eq!(s.preferred_color_scheme(), ColorScheme::Light);
    assert_eq!(s.normal_scheme(), NormalScheme::HostPreference);
    assert!(has(&s.frame(400, 300), [255; 3]));
    let update =
        |s: &mut LiveryDocumentSession, setter: fn(&mut LiveryDocumentSession) -> bool, paper| {
            let before = s.document().generation();
            assert!(setter(s));
            assert!(!s.document().has_current_frame());
            assert!(has(&s.frame(400, 300), paper));
            let after = s.document().generation();
            assert!(after > before);
            assert!(!setter(s));
            assert!(s.document().has_current_frame());
            s.frame(400, 300);
            assert_eq!(after, s.document().generation());
        };
    update(s, |s| s.set_page_defaults(Some(pair())), [211, 210, 209]);
    update(
        s,
        |s| s.set_normal_scheme(NormalScheme::Light),
        [211, 210, 209],
    );
    update(
        s,
        |s| s.set_preferred_color_scheme(ColorScheme::Dark),
        [14, 12, 10],
    );
    assert_eq!(s.page_defaults(), Some(pair()));
    assert!(s.page_is_unstyled());
    update(s, |s| s.set_page_defaults(None), [255; 3]);
}

#[test]
fn bare_children_inherit_the_configured_policy_but_never_the_pair() {
    let mut boxed = spawn_site(
        "https://example.test/index.html",
        Some(r#"<body><iframe srcdoc="<body>child</body>"></iframe>"#),
    );
    let s = livery(&mut boxed);
    s.set_normal_scheme(NormalScheme::Light);
    s.set_preferred_color_scheme(ColorScheme::Dark);
    s.set_page_defaults(Some(pair()));
    let frame = s.frame(400, 300);
    assert!(has(&frame, [14, 12, 10]));
    assert!(has(&frame, [255; 3]));
    let child = s.frames[0].document.as_ref().unwrap();
    assert_eq!(child.page_defaults(), None);
    assert_eq!(child.preferred_color_scheme(), ColorScheme::Dark);
    assert_eq!(child.normal_scheme(), NormalScheme::Light);
    s.set_normal_scheme(NormalScheme::HostPreference);
    assert!(!has(&s.frame(400, 300), [255; 3]));
    s.set_preferred_color_scheme(ColorScheme::Light);
    let frame = s.frame(400, 300);
    assert!(has(&frame, [211, 210, 209]));
    assert!(!has(&frame, [255; 3]));
}

#[test]
fn the_immediate_embedding_element_controls_the_preference_without_host_opt_in() {
    let mut boxed = spawn_site(
        "https://example.test/index.html",
        Some(
            r#"<body style='background:orange'><iframe style='color-scheme:dark' srcdoc="<style>html{color-scheme:light} @media (prefers-color-scheme:dark){div{background:lime;height:8px}}</style><div></div><iframe style='color-scheme:light' srcdoc='&lt;style&gt;html{color-scheme:dark}&lt;/style&gt;'></iframe>"></iframe>"#,
        ),
    );
    let s = livery(&mut boxed);
    let frame = s.frame(400, 300);
    assert!(has(&frame, [0, 255, 0]));
    assert!(has(&frame, [255; 3]));
    assert!(has(&frame, [18; 3]));
    let child = &s.frames[0];
    assert_eq!(
        child.document.as_ref().unwrap().preferred_color_scheme(),
        ColorScheme::Dark
    );
    assert_eq!(
        child.children[0]
            .document
            .as_ref()
            .unwrap()
            .preferred_color_scheme(),
        ColorScheme::Light
    );
}
