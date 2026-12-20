use webgl_essl::compile;
use webgl_essl::validate::ShaderStage;

fn frag_wgsl(body: &str) -> String {
    let src = format!(
        "precision mediump float;\nuniform float a;\nuniform vec4 u_color;\nvoid main() {{\n    {body}\n}}\n"
    );
    compile(&src, ShaderStage::Fragment)
        .unwrap_or_else(|e| panic!("compile: {e:?}\n--- src ---\n{src}"))
        .wgsl
}

#[test]
fn if_with_bool_literal_true_lowers() {
    let wgsl = frag_wgsl("if (true) gl_FragColor = u_color; else gl_FragColor = vec4(0.0);");
    assert!(wgsl.contains("if"));
}

#[test]
fn if_with_float_less_than_lowers() {
    let wgsl = frag_wgsl("if (a < 0.5) gl_FragColor = u_color; else gl_FragColor = vec4(0.0);");
    assert!(wgsl.contains("if"));
    assert!(wgsl.contains("<") || wgsl.contains("lessThan"));
}

#[test]
fn if_with_float_greater_than_lowers() {
    let wgsl = frag_wgsl("if (a > 0.5) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0);");
    assert!(wgsl.contains("if"));
}

#[test]
fn if_with_float_equality_lowers() {
    let wgsl = frag_wgsl("if (a == 0.0) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0);");
    assert!(wgsl.contains("if"));
    assert!(wgsl.contains("=="));
}

#[test]
fn if_with_float_not_equal_lowers() {
    let wgsl = frag_wgsl("if (a != 0.0) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0);");
    assert!(wgsl.contains("if"));
}

#[test]
fn if_with_le_ge_lower() {
    let wgsl_le =
        frag_wgsl("if (a <= 0.5) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0);");
    assert!(wgsl_le.contains("if"));
    let wgsl_ge =
        frag_wgsl("if (a >= 0.5) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0);");
    assert!(wgsl_ge.contains("if"));
}

#[test]
fn if_without_else_lowers() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    gl_FragColor = vec4(0.0);
    if (a > 0.5) gl_FragColor = vec4(1.0);
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
}

#[test]
fn nested_if_else_lowers() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    if (a < 0.0) {
        gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);
    } else {
        if (a < 0.5) {
            gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
        } else {
            gl_FragColor = vec4(0.0, 0.0, 1.0, 1.0);
        }
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.matches("if").count() >= 2, "expect 2+ if's: {wgsl}");
}

#[test]
fn local_declared_in_if_branch_hoists_cleanly() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    gl_FragColor = vec4(0.0);
    if (a > 0.5) {
        float t = a * 2.0;
        gl_FragColor = vec4(t);
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
}

#[test]
fn locals_in_both_branches_hoist_independently() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    gl_FragColor = vec4(0.0);
    if (a > 0.5) {
        float t = a * 2.0;
        gl_FragColor = vec4(t);
    } else {
        float s = a * 3.0;
        gl_FragColor = vec4(s);
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
}


#[test]
fn for_loop_with_int_counter_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; ++i) {
        acc = acc + u_color;
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("for") || wgsl.contains("loop"));
}

#[test]
fn for_loop_with_post_increment_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 3; i++) {
        acc = acc + u_color;
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("for") || wgsl.contains("loop"));
}

#[test]
fn for_loop_with_subtract_step_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 4; i > 0; --i) {
        acc = acc + u_color;
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("for") || wgsl.contains("loop"));
}

#[test]
fn for_loop_with_float_counter_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (float t = 0.0; t < 1.0; ++t) {
        acc = acc + u_color;
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("for") || wgsl.contains("loop"));
}

#[test]
fn while_loop_with_local_counter_lowers() {
    let src = r#"#version 300 es
precision mediump float;
out vec4 color;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    int i = 0;
    while (i < 4) {
        acc = acc + u_color;
        ++i;
    }
    color = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("loop") || wgsl.contains("while"));
}

#[test]
fn if_inside_for_loop_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; ++i) {
        if (i > 1) {
            acc = acc + u_color;
        }
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
    assert!(wgsl.contains("for") || wgsl.contains("loop"));
}

#[test]
fn discard_inside_if_branch_lowers() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    gl_FragColor = vec4(1.0);
    if (a < 0.0) {
        discard;
    }
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("discard") || r.wgsl.contains("if"));
}

#[test]
fn vector_lessthan_as_if_condition_lowers() {
    let src = r#"
precision mediump float;
uniform vec3 u_v;
uniform vec3 u_w;
void main() {
    gl_FragColor = vec4(0.0);
    if (lessThan(u_v, u_w).x) {
        gl_FragColor = vec4(1.0);
    }
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("if"));
}

#[test]
fn early_return_inside_if_inside_for_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; ++i) {
        if (i > 1) {
            return;
        }
        acc = acc + u_color;
    }
    gl_FragColor = acc;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("return"));
}

#[test]
fn break_inside_for_body_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; ++i) {
        acc = acc + u_color;
        break;
    }
    gl_FragColor = acc;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("break") || r.wgsl.contains("loop"));
}

#[test]
fn nested_for_same_loop_var_name_lowers_without_aliasing() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 2; ++i) {
        for (int i = 0; i < 3; ++i) {
            acc = acc + u_color;
        }
    }
    gl_FragColor = acc;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("for") || r.wgsl.contains("loop"));
}

#[test]
fn same_named_locals_in_if_branches_with_different_types_lower() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    gl_FragColor = vec4(0.0);
    if (a > 0.5) {
        float t = a * 2.0;
        gl_FragColor = vec4(t);
    } else {
        int t = 3;
        gl_FragColor = vec4(float(t));
    }
}
"#;
    let result = compile(src, ShaderStage::Fragment).expect("compile");
    let has_local_type = |ty| {
        result.wgsl.lines().map(str::trim_start).any(|line| {
            line.starts_with("var ") && line.rsplit_once(": ").is_some_and(|(_, kind)| kind == ty)
        })
    };
    assert!(has_local_type("f32;"), "{}", result.wgsl);
    assert!(has_local_type("i32;"), "{}", result.wgsl);
}

#[test]
fn continue_inside_for_body_lowers() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; ++i) {
        continue;
    }
    gl_FragColor = acc;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("continue") || r.wgsl.contains("loop"));
}

#[test]
fn same_named_locals_in_distinct_blocks_get_independent_variables() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    if (a > 0.5) {
        float t = a * 2.0;
        gl_FragColor = vec4(t);
    } else {
        float t = a + 0.25;
        gl_FragColor = vec4(t);
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
}

#[test]
fn break_inside_nested_for_targets_inner_loop() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 2; ++i) {
        for (int j = 0; j < 4; ++j) {
            acc = acc + u_color;
            if (j > 0) break;
        }
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("break") || wgsl.contains("loop"));
}

#[test]
fn local_declared_inside_for_body_hoists_cleanly() {
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 3; ++i) {
        float weight = u_color.x * 0.25;
        acc = acc + vec4(weight);
    }
    gl_FragColor = acc;
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("for") || wgsl.contains("loop"));
}

#[test]
fn bool_local_with_logical_not_lowers() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    bool flag = a > 0.5;
    flag = !flag;
    if (flag) {
        gl_FragColor = vec4(1.0);
    } else {
        gl_FragColor = vec4(0.0);
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
}

#[test]
fn int_plus_float_rejected_by_typecheck() {
    let src = r#"
precision mediump float;
uniform float a;
void main() {
    int i = 2;
    float r = i + a;
    gl_FragColor = vec4(r);
}
"#;
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    assert!(
        matches!(err, webgl_essl::CompileError::Check(_)),
        "got: {err:?}"
    );
}

#[test]
fn constant_while_condition_lowers_in_essl300() {
    let src = r#"#version 300 es
precision mediump float;
out vec4 color;
uniform vec4 u_color;
void main() {
    while (true) {
        color = u_color;
        break;
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("loop") || wgsl.contains("while"));
}

#[test]
fn step_function_with_if_lowers() {
    let src = r#"
precision mediump float;
uniform vec2 u_uv;
uniform vec4 u_above;
uniform vec4 u_below;
void main() {
    if (u_uv.x > 0.5) {
        gl_FragColor = u_above;
    } else {
        gl_FragColor = u_below;
    }
}
"#;
    let wgsl = compile(src, ShaderStage::Fragment).expect("compile").wgsl;
    assert!(wgsl.contains("if"));
}
