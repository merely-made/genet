/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compound assignment on writable variable, indexed and masked targets.

use webgl_essl::CompileError;
use webgl_essl::compile;
use webgl_essl::validate::ShaderStage;

fn frag_wgsl(body: &str) -> String {
    let src = format!(
        "precision mediump float;\nuniform float a;\nuniform vec3 v;\nvoid main() {{\n    {body}\n}}\n"
    );
    compile(&src, ShaderStage::Fragment)
        .unwrap_or_else(|e| panic!("compile: {e:?}\n--- src ---\n{src}"))
        .wgsl
}

// ---------- float locals -------------------------------------------

#[test]
fn float_add_assign_lowers() {
    let wgsl = frag_wgsl("float t = a; t += 0.5; gl_FragColor = vec4(t);");
    assert!(wgsl.contains("vec4"));
}

#[test]
fn float_sub_assign_lowers() {
    let wgsl = frag_wgsl("float t = a; t -= 0.5; gl_FragColor = vec4(t);");
    assert!(wgsl.contains("vec4"));
}

#[test]
fn float_mul_assign_lowers() {
    let wgsl = frag_wgsl("float t = a; t *= 2.0; gl_FragColor = vec4(t);");
    assert!(wgsl.contains("vec4"));
}

#[test]
fn float_div_assign_lowers() {
    let wgsl = frag_wgsl("float t = a; t /= 2.0; gl_FragColor = vec4(t);");
    assert!(wgsl.contains("vec4"));
}

// ---------- int locals ---------------------------------------------

#[test]
fn int_add_assign_in_for_loop_lowers() {
    // Appendix A requires the loop var to be declared in the
    // for-init, so the receipt threads `i += 1` through the
    // step slot rather than recovering `i` from outside.
    let src = r#"
precision mediump float;
uniform vec4 u_color;
void main() {
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; i += 1) {
        acc = acc + u_color;
    }
    gl_FragColor = acc;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("for") || r.wgsl.contains("loop"));
}

// ---------- vec3 locals --------------------------------------------

#[test]
fn vec3_add_assign_lowers() {
    let wgsl = frag_wgsl("vec3 acc = v; acc += vec3(0.1); gl_FragColor = vec4(acc, 1.0);");
    assert!(wgsl.contains("vec4"));
}

#[test]
fn vec3_mul_assign_by_vec3_lowers() {
    let wgsl = frag_wgsl("vec3 acc = v; acc *= vec3(0.5); gl_FragColor = vec4(acc, 1.0);");
    assert!(wgsl.contains("vec4"));
}

#[test]
fn vec3_mul_assign_by_scalar_lowers() {
    let wgsl = frag_wgsl("vec3 acc = v; acc *= 2.0; gl_FragColor = vec4(acc, 1.0);");
    assert!(wgsl.contains("vec4"));
}

// ---------- rejection: compound on non-local LHS -------------------

/// HAPPY (corrected). Earlier assumption: vertex varyings are
/// write-only and `v += rhs` must error. ESSL 1.00 / 3.00
/// actually permit reading vertex outputs (reading returns the
/// current value). With the lowering's matrix-output read path
/// added (and the existing vec3 store path), the compound
/// assign now lowers.
#[test]
fn compound_assign_to_varying_lowers() {
    let src = r#"
attribute vec3 a_position;
varying vec3 v_color;
void main() {
    v_color = vec3(0.0);
    v_color += vec3(0.5);
    gl_Position = vec4(a_position, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
}

/// Compound assignment reuses the selected component pointer.
#[test]
fn compound_add_assign_on_single_component_swizzle_lowers() {
    let src = r#"
precision mediump float;
uniform vec3 v;
void main() {
    vec3 acc = v;
    acc.x += 0.5;
    gl_FragColor = vec4(acc, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn compound_mul_assign_on_single_component_swizzle_lowers() {
    let src = r#"
precision mediump float;
uniform vec3 v;
void main() {
    vec3 acc = v;
    acc.y *= 2.0;
    gl_FragColor = vec4(acc, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

/// Compound assignment through a struct field writes through its address.
#[test]
fn compound_add_assign_on_struct_field_lowers() {
    let src = r#"
precision mediump float;
struct Acc { vec3 color; float weight; };
uniform vec3 u_inc;
void main() {
    Acc a;
    a.color = vec3(0.0);
    a.weight = 0.0;
    a.color += u_inc;
    a.weight += 0.25;
    gl_FragColor = vec4(a.color * a.weight, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn exact_ogles_chained_swizzle_assignment_and_increment_link() {
    let vertex =
        include_str!("../../../tests/wpt/webgl/tests/conformance/ogles/GL/default/default.vert");
    for fragment in [
        include_str!(
            "../../../tests/wpt/webgl/tests/conformance/ogles/GL/build/CorrectSwizzle1_frag.frag"
        ),
        include_str!(
            "../../../tests/wpt/webgl/tests/conformance/ogles/GL/build/CorrectSwizzle2_frag.frag"
        ),
    ] {
        webgl_essl::compile_linked(vertex, fragment).unwrap();
    }
}

#[test]
fn writable_masks_reject_repeated_lanes_in_every_expression_form() {
    for expression in ["v.xx = vec2(1.0)", "v.xx += vec2(1.0)", "++v.xx", "(v.xx)++"] {
        let source = format!(
            "precision mediump float; void main() {{ vec4 v = vec4(0.0); vec2 a = {expression}; gl_FragColor = vec4(a, v.zw); }}"
        );
        assert!(matches!(compile(&source, ShaderStage::Fragment), Err(CompileError::Lower(_))));
    }
}

#[test]
fn signed_and_unsigned_mask_and_dynamic_subscript_are_writable() {
    let source = r#"#version 300 es
precision mediump float;
out vec4 color;
void main() {
    uvec4 a = uvec4(1u, 2u, 3u, 4u);
    ivec4 b = ivec4(5, 6, 7, 8);
    int i = 0;
    uint old = (a.yx[i++])++;
    ivec2 result = (b.wx += b.yz--);
    color = vec4(float(old), float(i), vec2(result));
}"#;
    compile(source, ShaderStage::Fragment).unwrap();
}

/// HAPPY. Compound matrix-index assign on a column-split
/// output: load the column variable, fold in rhs, store back
/// to the same column variable.
#[test]
fn compound_add_assign_on_matrix_index_column_lowers() {
    let src = r#"
attribute vec3 a;
varying mat4 v_xform;
uniform vec4 u_col;
void main() {
    v_xform = mat4(1.0);
    v_xform[0] += u_col;
    gl_Position = vec4(a, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
}
