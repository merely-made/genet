// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn iframe_media_preference_and_used_scheme_are_distinct_in_reftests() {
    let dir = fixture_dir("page_defaults");
    for (embedding, child, mismatch) in [
        ("dark", "light", true),
        ("dark", "dark", false),
        ("light", "dark", true),
        ("light", "light", false),
    ] {
        let html = format!(
            r#"<body style="background:orange"><iframe style="color-scheme:{embedding}" srcdoc="<style>html{{color-scheme:{child}}}@media(prefers-color-scheme:{embedding}){{div{{background:lime;height:9px}}}}</style><div></div>"></iframe></body>"#
        );
        let list = composited(&dir, &html);
        assert!(has_rect(&list, [0., 1., 0.]), "{html}");
        let value = if child == "dark" { 18. / 255. } else { 1. };
        assert_eq!(has_rect(&list, [value; 3]), mismatch, "{html}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
