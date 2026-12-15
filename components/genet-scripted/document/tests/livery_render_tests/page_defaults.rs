// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn child_media_follows_the_embedding_element_at_load_and_on_live_changes() {
    let mut doc=LiveryScriptedDocument::<BoaEngine>::parse(r#"<body style="background:orange"><iframe id="f" style="color-scheme:dark" srcdoc='<style>html{color-scheme:light} @media(prefers-color-scheme:dark){div{background:lime;height:7px}}</style><div></div><script>globalThis.q=matchMedia("(prefers-color-scheme: dark)");globalThis.initial=q.matches;globalThis.flips=0;q.onchange=()=>globalThis.flips++</script>'></iframe></body>"#).unwrap();
    doc.pump(0.);
    let initial = doc
        .rt
        .eval("document.getElementById('f').contentWindow.initial")
        .unwrap();
    assert_eq!(doc.rt.value_to_string(&initial).unwrap(), "true");
    let has = |s: &netrender::Scene, color| {
        s.ops
            .iter()
            .any(|op| matches!(op,netrender::SceneOp::Rect(r) if r.color==color))
    };
    let dark = doc.frame(400, 300);
    assert!(has(&dark, [0., 1., 0., 1.]));
    assert!(has(&dark, [1.; 4]));
    doc.rt
        .eval("document.getElementById('f').style.colorScheme='light'")
        .unwrap();
    let light = doc.frame(400, 300);
    assert!(!has(&light, [0., 1., 0., 1.]));
    assert!(!has(&light, [1.; 4]));
    doc.pump(16.);
    let answer=doc.rt.eval("var child=document.getElementById('f').contentWindow; [child.q.matches,child.flips].join(':')").unwrap();
    assert_eq!(doc.rt.value_to_string(&answer).unwrap(), "false:1");
    doc.rt
        .eval("child.document.documentElement.style.colorScheme='dark'")
        .unwrap();
    let changed = doc.frame(400, 300);
    let c = 18. / 255.;
    assert!(has(&changed, [c, c, c, 1.]));
}
