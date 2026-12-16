// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage;
use webgl_essl::{compile_artifact, parse_source};

#[test]
fn es_guards_keep_precision_and_only_the_selected_shader() {
    let shader = r#"/* #include never-processed */
#ifdef GL_ES
precision mediump float;
#else
#error inactive
#endif
#if defined(MISSING) && MISSING / 0
#error inactive
#elif defined GL_FRAGMENT_PRECISION_HIGH && __VERSION__ == 100
void main() { gl_FragColor = vec4(float(GL_ES)); }
#else
#error selected the wrong language
#endif
"#;
    assert!(compile_artifact(shader, ShaderStage::Fragment).is_ok());
}

#[test]
fn blanked_branches_do_not_shift_shader_diagnostics() {
    let shader = "#version 300 es\n#if 0\n\u{03c0}@@\n#endif\n@\n";
    let error = parse_source(shader).unwrap_err();
    assert_eq!(error.span.start, shader.rfind('@').unwrap());
    assert!(parse_source("#if UNKNOWN\nvoid main() {}\n#endif\n").is_err());
    assert!(parse_source("#ifdef GL_ES\nvoid main() {}\n").is_err());
    assert!(parse_source("#if 1\n#else\n#else\n#endif\n").is_err());
}
