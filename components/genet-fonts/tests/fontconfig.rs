// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

#![cfg(target_os = "linux")]

use genet_fonts::{FontSet, GlyphOutlines, RunShaper, RunStyle, ShapedRun};
use std::fs;
use std::process::Command;

const AHEM: &[u8] = include_bytes!("../../../tests/wpt/tests/fonts/Ahem.ttf");
const CANVAS: &[u8] = include_bytes!("../../../tests/wpt/tests/fonts/CanvasTest.ttf");
const ALIAS: &str = "Configured Alias";

#[test]
fn fontconfig_aliases_and_implicit_text_fallback() {
    // Fontconfig configuration is process-wide. Give just this test its own
    // two bundled faces, one alias and an unsuitable first fallback. Avoid
    // requiring particular fonts, locales or distro rules on the host.
    if std::env::var_os("GENET_FONTCONFIG_CHILD").is_some() {
        check_collection();
        return;
    }
    let temp = std::env::temp_dir().join(format!("genet-fontconfig-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    fs::create_dir(temp.join("fonts")).unwrap();
    fs::create_dir(temp.join("cache")).unwrap();
    fs::write(temp.join("fonts/Ahem.ttf"), AHEM).unwrap();
    fs::write(temp.join("fonts/CanvasTest.ttf"), CANVAS).unwrap();
    let config = temp.join("fonts.conf");
    fs::write(
        &config,
        r#"<fontconfig>
          <dir prefix="relative">fonts</dir>
          <cachedir prefix="relative">cache</cachedir>
          <alias binding="strong">
            <family>Configured Alias</family>
            <accept><family>Ahem</family></accept>
          </alias>
          <match target="scan">
            <test name="family"><string>CanvasTest</string></test>
            <edit name="outline" mode="assign"><bool>false</bool></edit>
          </match>
          <match target="pattern">
            <edit name="family" mode="append_last"><string>CanvasTest</string></edit>
          </match>
        </fontconfig>"#,
    )
    .unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .current_dir(&temp)
        .env("FONTCONFIG_FILE", config)
        .env("GENET_FONTCONFIG_CHILD", "1")
        .status()
        .unwrap();
    fs::remove_dir_all(temp).unwrap();
    assert!(child.success());
}

fn shape(fonts: &mut FontSet, family: &str, text: &str) -> ShapedRun {
    let style = RunStyle {
        families: family,
        ..RunStyle::default()
    };
    RunShaper::new().shape(fonts, text, &style)
}

fn check_collection() {
    let mut fonts = FontSet::new();
    let collection = &mut fonts.context_mut().collection;
    let installed = collection.family_id("Ahem").unwrap();
    assert_eq!(collection.family_id(ALIAS), Some(installed));
    assert_eq!(collection.family_id("Absent"), None);
    assert_eq!(collection.family_id("Absent\0Family"), None);
    let alias = shape(&mut fonts, ALIAS, "123");
    let mut paths = GlyphOutlines::default();
    assert_eq!(alias.advance, 30.0);
    for glyph in &alias.glyphs {
        let path = paths.glyph(&alias.fonts[glyph.font], glyph.id).unwrap();
        assert!(!path.path.elements().is_empty());
    }
    let implicit = shape(&mut fonts, "Absent", "123");
    assert!(implicit.fonts[0].data.data.data() == AHEM);
    assert_eq!(implicit.metrics, alias.metrics);
    assert_eq!(implicit.advance, alias.advance);
    let later = shape(&mut fonts, "Absent, CanvasTest", "DDD");
    assert!(later.fonts[0].data.data.data() == CANVAS);

    // Neither a cached alias nor a cached miss can shadow a web face.
    for family in [ALIAS, "Absent"] {
        assert!(fonts.register_face(CANVAS.to_vec(), family, &[]));
        assert!(shape(&mut fonts, family, "DDD").fonts[0].data.data.data() == CANVAS);
    }
    let mut isolated = FontSet::without_system_fonts();
    assert_eq!(isolated.context_mut().collection.family_id(ALIAS), None);
    assert!(shape(&mut isolated, ALIAS, "123").glyphs.is_empty());
}
