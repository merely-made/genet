// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::Fragment;
use webgl_essl::{CompileError, compile};

fn source(version: &str, declarations: &str, main: &str) -> String {
    let (output, color) = if version.is_empty() {
        ("", "gl_FragColor")
    } else {
        ("out vec4 color;", "color")
    };
    format!("{version}precision highp float;\n{output}\n{declarations}\n{main}")
        .replace("COLOR", color)
}

#[test]
fn scalar_geometric_builtins_lower_to_valid_wgsl_in_both_profiles() {
    for version in ["", "#version 300 es\n"] {
        let source = source(
            version,
            "uniform float x;",
            "void main() {
                float product = dot(x, .5);
                float unit = normalize(x);
                float facing = faceforward(.625, x, 1.0);
                float mirror = reflect(x, 1.0);
                float through = refract(x, 1.0, .75);
                float internal = refract(x, 1.0, 2.0);
                COLOR = vec4(product + unit, facing, mirror, through + internal);
            }",
        );
        let shader = compile(&source, Fragment).unwrap();
        assert!(!shader.wgsl.contains("dot("));
        assert!(!shader.wgsl.contains("refract("));
        assert!(shader.wgsl.contains("sqrt("));
        naga::front::wgsl::parse_str(&shader.wgsl).unwrap();
    }
}

#[test]
fn scalar_geometry_boolean_vectors_and_xor_fold_at_file_scope() {
    for version in ["", "#version 300 es\n"] {
        let source = source(
            version,
            "const float product = dot(.5, .25);
             const float unit = normalize(-.25);
             const float facing = faceforward(.625, 1.0, 1.0);
             const float mirror = reflect(-.25, 1.0);
             const float internal = refract(.125, 1.0, 2.0);
             const float through = refract(-1.0, 1.0, .75);
             const bvec2 matchBits = equal(bvec2(true, false), bvec2(false));
             const bvec2 different = notEqual(bvec2(true, false), bvec2(false));
             const bool correct = (false ^^ matchBits.y) && different.x;",
            "void main() {
                 COLOR = correct ? vec4(product, unit + 1.5, mirror + internal, 1.0)
                                 : vec4(facing, through, 0.0, 1.0);
             }",
        );
        let shader = compile(&source, Fragment).unwrap();
        assert!(shader.wgsl.contains("0.125"));
        naga::front::wgsl::parse_str(&shader.wgsl).unwrap();
    }
}

#[test]
fn xor_requires_scalar_bools_and_does_not_relax_legacy_bitwise_rules() {
    for version in ["", "#version 300 es\n"] {
        for invalid in ["1 ^^ 0", "true ^^ 1", "bvec2(true) ^^ bvec2(false)"] {
            let source = source(
                version,
                "",
                &format!("void main() {{ bool b = {invalid}; }}"),
            );
            assert!(matches!(
                compile(&source, Fragment),
                Err(CompileError::Check(_))
            ));
        }
        for invalid in [
            "equal(bvec2(true), bvec3(false))",
            "notEqual(bvec2(true), ivec2(0))",
            "lessThan(bvec2(true), bvec2(false))",
        ] {
            let source = source(
                version,
                "",
                &format!("void main() {{ bvec2 b = {invalid}; }}"),
            );
            assert!(matches!(
                compile(&source, Fragment),
                Err(CompileError::Check(_))
            ));
        }
    }
    let body = "void main() { COLOR = vec4(float(5 ^ 3)); }";
    assert!(matches!(
        compile(&source("", "", body), Fragment),
        Err(CompileError::Validate(_))
    ));
    compile(&source("#version 300 es\n", "", body), Fragment).unwrap();
}

#[test]
fn vector_and_matrix_column_geometric_overloads_keep_their_native_shapes() {
    let source = source(
        "#version 300 es\n",
        "uniform vec2 motion;",
        "void main() {
            mat2 basis = mat2(1.0);
            vec2 u = normalize(motion);
            vec2 m = reflect(u, basis[0]);
            vec2 t = refract(u, basis[1], 0.5);
            vec2 n = faceforward(basis[0], motion, basis[1]);
            bvec2 bits = notEqual(bvec2(true, false), equal(m, n));
            COLOR = vec4(dot(m, basis[0]), t.x, vec2(bits));
        }",
    );
    let shader = compile(&source, Fragment).unwrap();
    assert!(shader.wgsl.contains("normalize("));
    assert!(shader.wgsl.contains("dot("));
}
