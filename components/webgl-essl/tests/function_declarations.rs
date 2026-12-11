// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::Fragment;
use webgl_essl::{compile, compile_linked};

fn source(version: &str, declarations: &str, body: &str) -> String {
    let (output, color) = if version.is_empty() {
        ("", "gl_FragColor")
    } else {
        ("out vec4 color;", "color")
    };
    format!("{version}precision mediump float;\n{output}\n{declarations}\n{body}")
        .replace("COLOR", color)
}

#[test]
fn forward_prototypes_resolve_overloads_and_preserve_reachable_uniforms() {
    for version in ["", "#version 300 es\n"] {
        let fragment = source(
            version,
            "uniform float activeValue;
             float pick(float);
             float pick(vec2 unusedName);
             float unused(float);",
            "void main() { COLOR = vec4(pick(vec2(0.25))); }
             float pick(vec2 v) { if (v.x > 0.0) return pick(v.x); else return 0.0; }
             float pick(float f) { return activeValue + f; }",
        );
        let vertex = format!("{version}void main() {{ gl_Position = vec4(0.0); }}");
        let linked = compile_linked(&vertex, &fragment).expect("valid forward overload signatures");
        assert!(
            linked
                .reflection
                .active_uniforms
                .iter()
                .any(|entry| entry.name == "activeValue")
        );
    }
}

#[test]
fn prototypes_validate_resolution_qualifiers_and_lexical_placement() {
    let cases = [
        (
            "",
            "void main() { COLOR = vec4(missing(1.0)); } float missing(float a) { return a; }",
        ),
        (
            "float later(float);",
            "void main() { COLOR = vec4(later(1.0)); }",
        ),
        (
            "float delta(out float);",
            "float delta(inout float a) { return a; } void main() {}",
        ),
        (
            "float delta(const in float);",
            "float delta(in float a) { return a; } void main() {}",
        ),
        (
            "mediump float val(lowp float);",
            "mediump float val(highp float a) { return a; } void main() {}",
        ),
        (
            "float val(float);",
            "int val(float a) { return 1; } void main() {}",
        ),
        (
            "float blend(float);",
            "float blend(float a) { return a; } void main() { float blend = 0.0; COLOR = vec4(blend(1.0)); }",
        ),
        ("float blend(float); float blend;", "void main() {}"),
        ("int main(float);", "void main() {}"),
        ("", "void main() { float local(float); }"),
        (
            "float expand(float);",
            "void main() { COLOR = vec4(expand(1.0)); } float expand(float a) { return expand(a); }",
        ),
        (
            "",
            "void a(float f) {} void a(int x) {} void a(int x) {} void main() {}",
        ),
    ];
    for version in ["", "#version 300 es\n"] {
        for (decl, body) in cases {
            let shader = source(version, decl, body);
            assert!(compile(&shader, Fragment).is_err(), "accepted {shader}");
        }
    }
    let decl = "float val(float); float val(float);";
    let body = "void main() { COLOR = vec4(val(0.25)); } float val(float x) { return x; }";
    assert!(compile(&source("", decl, body), Fragment).is_err());
    compile(&source("#version 300 es\n", decl, body), Fragment).unwrap();
}

#[test]
fn fixed_formals_copy_whole_arrays_by_exact_shape_and_direction() {
    for version in ["", "#version 300 es\n"] {
        let declarations = "const int SIZE = 1 + 1;
            uniform float values[2];
            void set(out float[SIZE]);
            float useArray(inout float a[2], const in float b[2]);
            float useArray(in float a[3], const in float b[2]);";
        let body = "void main() {
                float a[SIZE]; set(a);
                float x = useArray(a, values);
                COLOR = vec4(a[0], a[1], x, 1.0);
             }
             void set(out float data[2]) { data[0] = 0.25; data[1] = 0.5; }
             float useArray(inout float a[SIZE], const in float b[2]) {
                a[0] += b[0]; return a[1] + b[1];
             }
             float useArray(in float a[3], const in float b[2]) { return a[0] + b[0]; }";
        let shader = source(version, declarations, body);
        compile(&shader, Fragment).unwrap();
        let bad_size = body.replace("float a[SIZE]", "float a[3]");
        assert!(compile(&source(version, declarations, &bad_size), Fragment).is_err());
        let readonly = body.replace("set(a);", "set(values);");
        assert!(compile(&source(version, declarations, &readonly), Fragment).is_err());
    }
}

#[test]
fn structure_equality_compares_nested_matrices_boolean_vectors_and_array_fields() {
    for version in ["", "#version 300 es\n"] {
        let decl = "struct Inner { bvec2 test; mat2 basis; };
            struct Cell { Inner data; ivec2 key; };
            Cell value() { return Cell(Inner(bvec2(true, false), mat2(1.0)), ivec2(1, 2)); }";
        let body = "void main() { Cell a = value(); Cell b = value();
            bool same = a == b; b.data.basis[1][0] = 0.5;
            COLOR = vec4(float(same), float(a != b), 0.0, 1.0);
        }";
        compile(&source(version, decl, body), Fragment).unwrap();
        let array_decl = "struct Info { float values[2]; };";
        let array_body = "void main() { Info a; Info b;
            a.values[0] = 0.25; b.values[0] = 0.25;
            a.values[1] = 0.5; b.values[1] = 0.75;
            COLOR = vec4(float(a != b), 0.0, 0.0, 1.0);
        }";
        assert_eq!(
            compile(&source(version, array_decl, array_body), Fragment).is_ok(),
            !version.is_empty(),
        );
    }
}
