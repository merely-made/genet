use webgl_essl::parse_source;
use webgl_essl::validate::{ShaderStage, WebGlDiagnosticKind, validate};

fn validate_src(src: &str, stage: ShaderStage) -> webgl_essl::validate::ValidationResult {
    let tu = parse_source(src).unwrap_or_else(|e| panic!("parse: {}", e.display(src)));
    validate(&tu, src, stage)
}

fn r12_count(r: &webgl_essl::validate::ValidationResult) -> usize {
    r.errors
        .iter()
        .filter(|d| matches!(d.kind, WebGlDiagnosticKind::IndirectArrayIndex))
        .count()
}

#[test]
fn literal_int_index_passes_r12() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    gl_FragColor = m[0];
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(r12_count(&r), 0, "literal index should pass R12");
}

#[test]
fn loop_var_index_passes_r12() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; ++i) {
        acc += m[i];
    }
    gl_FragColor = acc;
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(
        r12_count(&r),
        0,
        "loop induction var should pass R12: {:#?}",
        r.errors
    );
}

#[test]
fn constant_arithmetic_index_passes_r12() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    gl_FragColor = m[2 + 1];
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(r12_count(&r), 0, "constant arithmetic should pass R12");
}

#[test]
fn loop_var_plus_constant_passes_r12() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 3; ++i) {
        acc += m[i + 1];
    }
    gl_FragColor = acc;
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(r12_count(&r), 0, "loop_var + const should pass R12");
}

#[test]
fn dynamic_uniform_index_emits_r12() {
    let src = r#"
precision mediump float;
uniform int idx;
uniform mat4 m;
void main() {
    gl_FragColor = m[idx];
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(r12_count(&r), 1, "dynamic uniform index should fail R12");
}

#[test]
fn non_loop_var_index_emits_r12() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    int j = 1;
    gl_FragColor = m[j];
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(r12_count(&r), 1, "non-loop-var index should fail R12");
}

#[test]
fn loop_var_used_outside_loop_emits_r12() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    for (int k = 0; k < 4; ++k) {}
    int k = 1;
    gl_FragColor = m[k];
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(r12_count(&r), 1, "loop var outside loop should fail R12");
}

#[test]
fn nested_loops_both_vars_accepted_as_indices() {
    let src = r#"
precision mediump float;
uniform mat4 m;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 2; ++i) {
        for (int j = 0; j < 2; ++j) {
            acc += m[i] + m[j];
        }
    }
    gl_FragColor = acc;
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(
        r12_count(&r),
        0,
        "both loop vars should pass: {:#?}",
        r.errors
    );
}

#[test]
fn essl_300_relaxes_r12() {
    let src = r#"#version 300 es
precision mediump float;
uniform int idx;
uniform mat4 m;
out vec4 out_color;
void main() {
    out_color = m[idx];
}
"#;
    let r = validate_src(src, ShaderStage::Fragment);
    assert_eq!(
        r12_count(&r),
        0,
        "ESSL 3.00 should not fire R12: {:#?}",
        r.errors
    );
}
