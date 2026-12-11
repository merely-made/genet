// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{
    CompileError, check::TypeDiagnosticKind, compile, compile_artifact, compile_linked,
};

#[test]
fn output_and_inout_accept_value_locations_in_both_versions() {
    for (header, output, color) in [
        ("", "", "gl_FragColor"),
        ("#version 300 es\n", "out vec4 color;", "color"),
    ] {
        let fragment = format!(
            "{header}precision highp float;\n{output}\n
             void write(out vec2 dst) {{ dst = vec2(1.0, 0.25); }}
             float update(inout float x, float y) {{
                 if (y > 0.0) {{ x += y; return x; }}
                 x = 0.0;
                 return x;
             }}
             void relay(out vec2 a, inout float b) {{ write(a); update(b, 0.25); }}
             void main() {{
                 vec4 lanes = vec4(0.5);
                 relay(lanes.yx, lanes.z);
                 float result = update(lanes.w, 0.25);
                 {color} = vec4(lanes.xy, lanes.z, result);
             }}"
        );
        let lowered = compile(&fragment, Fragment).unwrap();
        let module = naga::front::wgsl::parse_str(&lowered.wgsl).unwrap();
        assert!(module.functions.iter().any(|(_, f)| {
            f.arguments
                .iter()
                .any(|a| matches!(module.types[a.ty].inner, naga::TypeInner::Pointer { .. }))
        }));
    }
}

#[test]
fn nested_locations_index_matrix_columns_struct_members_and_swizzle_masks() {
    let fragment = r#"#version 300 es
        precision highp float;
        struct Data { vec4 v; float values[2]; mat2 basis; };
        out vec4 color;
        void write(out float value) { value = 0.25; }
        void add(inout vec2 v) { v += vec2(0.25); }
        void main() {
            Data items[2];
            int i = 0;
            int j = 0;
            write(items[i++].values[j++]);
            add(items[0].basis[j++]);
            write(items[0].v.wy[i++]);
            color = vec4(items[0].values[0], items[0].basis[1].x, items[0].v.y, 1.0);
        }
    "#;
    compile(fragment, Fragment).unwrap();
}

#[test]
fn outputs_reject_readonly_storage_non_locations_repeated_masks_and_loop_counters() {
    let shared = "void write(out float x) { x = 1.0; }";
    for (introductions, body) in [
        ("attribute float a;", "write(a);"),
        ("uniform vec2 u;", "write(u.x);"),
        ("void f(const in float p) { write(p); }", "f(0.25);"),
        ("", "const float c = 0.25; write(c);"),
        ("", "float x = 0.25; write(x + 1.0);"),
        ("", "float values[2]; write(values);"),
        ("", "for (float i = 0.0; i < 2.0; i++) { write(i); }"),
    ] {
        let source =
            format!("{shared} {introductions} void main() {{ {body} gl_Position = vec4(0.0); }}");
        assert!(
            matches!(compile(&source, Vertex), Err(CompileError::Check(diagnostics))
                if diagnostics.iter().any(|error| matches!(error.kind, TypeDiagnosticKind::InvalidOutputArgument { .. }))),
            "expected a value-location diagnostic for {source}"
        );
    }
    for arg in ["v.xx", "v.wwyx.xx"] {
        let source = format!(
            "void write(out vec2 x) {{ x = vec2(1.0); }}
             void main() {{ vec4 v = vec4(0.0); write({arg}); gl_Position = v; }}"
        );
        assert!(
            compile(&source, Vertex).is_err(),
            "accepted replicated mask {arg}"
        );
    }
    let shadowed = format!(
        "{shared} void main() {{ for (int i = 0; i < 2; i++) {{ {{ float i = 0.0; write(i); }} }}
         gl_Position = vec4(0.0); }}"
    );
    compile(&shadowed, Vertex).unwrap();
}

#[test]
fn copyback_counts_as_a_legacy_color_write_and_as_a_fragment_depth_export() {
    let vertex = "void main() { gl_Position = vec4(1.0); }";
    let fragment = "precision highp float; void paint(out vec4 c) { c = vec4(1.0); }
        void main() { paint(gl_FragColor); }";
    assert!(
        compile_linked(vertex, fragment)
            .unwrap()
            .reflection
            .legacy_color_output
    );
    let mixed = fragment.replace(
        "paint(gl_FragColor);",
        "paint(gl_FragColor); paint(gl_FragData[0]);",
    );
    assert!(matches!(
        compile(&mixed, Fragment),
        Err(CompileError::Validate(_))
    ));

    let vertex = "#version 300 es\nvoid main() { gl_Position = vec4(1.0); }";
    let fragment = "#version 300 es\nprecision highp float; out vec4 color;
        void depth(out float value) { value = 0.25; }
        void main() { depth(gl_FragDepth); color = vec4(1.0); }";
    let linked = compile_linked(vertex, fragment).unwrap();
    assert!(linked.fragment_wgsl.contains("@builtin(frag_depth)"));
    assert!(linked.fragment_without_depth_wgsl.is_some());
}

#[test]
fn vertex_output_copyback_is_preserved_by_transform_feedback_lowering() {
    let vertex = compile_artifact(
        "#version 300 es
         out vec2 captured;
         void update(inout vec2 s, out float spare) {
             s += vec2(0.25, 0.5);
             spare = 0.75;
         }
         void main() {
             vec4 lanes = vec4(0.25);
             update(lanes.yx, lanes.w);
             captured = lanes.xw;
             gl_Position = vec4(0.0);
         }",
        Vertex,
    )
    .unwrap();
    let fragment = compile_artifact(
        "#version 300 es
         precision highp float;
         out vec4 color;
         void main() { color = vec4(1.0); }",
        Fragment,
    )
    .unwrap();
    let capture =
        webgl_essl::lower::compile_capture(&vertex, &fragment, &["captured".to_owned()]).unwrap();
    assert_eq!(capture.varyings[0].word_count, 2);
    naga::front::wgsl::parse_str(&capture.wgsl).unwrap();
}
