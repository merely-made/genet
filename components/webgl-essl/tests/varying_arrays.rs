// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::lower::compile_capture;
use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{compile_artifact, compile_linked};

const VERTEX: &str = "#version 300 es
out float values[3];
out vec2 pairs[2];
flat out ivec2 exact[1];
void store(out vec2 dst, float value) { dst = vec2(value, value + 0.25); }
void main() {
    int i = int(gl_VertexID);
    values[0] = 0.25;
    values[1] = 0.5;
    values[2] = 0.75;
    pairs[0] = vec2(0.0);
    store(pairs[i++], values[i]);
    exact[0] = ivec2(i, 7);
    gl_Position = vec4(0.0, 0.0, 0.0, 1.0);
    if (i == 2) return;
}";

const FRAGMENT: &str = "#version 300 es
precision highp float;
flat in ivec2 exact[1];
in vec2 pairs[2];
in float values[3];
out vec4 color;
vec2 selectValue(int i) { return pairs[i]; }
void main() {
    int i = exact[0].x;
    vec2 pair = selectValue(i - 1);
    color = vec4(pair, values[i++], float(i));
}";

#[test]
fn varyings_reserve_array_locations_and_ignore_fragment_declaration_order() {
    let linked = compile_linked(VERTEX, FRAGMENT).unwrap();
    let varyings = &linked.reflection.varyings;
    assert_eq!(
        varyings
            .iter()
            .map(|v| (v.name.as_str(), v.location, v.array_length))
            .collect::<Vec<_>>(),
        [
            ("values", 0, Some(3)),
            ("pairs", 3, Some(2)),
            ("exact", 5, Some(1))
        ]
    );
    for source in [&linked.vertex_wgsl, &linked.fragment_wgsl] {
        naga::front::wgsl::parse_str(source).unwrap();
        assert!(source.contains("@location(5)"));
        assert!(source.contains("@interpolate(flat)"));
    }
}

#[test]
fn capture_selects_array_elements_in_requested_order_and_rejects_overlap() {
    let vertex = compile_artifact(VERTEX, Vertex).unwrap();
    let fragment = compile_artifact(FRAGMENT, Fragment).unwrap();
    let selected = ["pairs[1]", "values[0]", "values[2]", "gl_Position"];
    let capture = compile_capture(&vertex, &fragment, &selected.map(str::to_owned)).unwrap();
    assert_eq!(
        capture
            .varyings
            .iter()
            .map(|v| (v.name.as_str(), v.size, v.word_count))
            .collect::<Vec<_>>(),
        [
            ("pairs[1]", 1, 2),
            ("values[0]", 1, 1),
            ("values[2]", 1, 1),
            ("gl_Position", 1, 4)
        ]
    );
    naga::front::wgsl::parse_str(&capture.wgsl).unwrap();
    let whole = compile_capture(&vertex, &fragment, &["pairs".to_owned()]).unwrap();
    assert_eq!(
        (whole.varyings[0].size, whole.varyings[0].word_count),
        (2, 4)
    );
    for name in [
        "pairs[2]",
        "pairs[-1]",
        "pairs[00]",
        "pairs[1][0]",
        "gl_Position[0]",
    ] {
        assert!(
            compile_capture(&vertex, &fragment, &[name.to_owned()]).is_err(),
            "{name}"
        );
    }
    assert!(compile_capture(&vertex, &fragment, &["pairs".into(), "pairs[1]".into()]).is_err());
}

#[test]
fn mismatched_array_shapes_and_readonly_fragment_inputs_are_rejected() {
    let vertex = "#version 300 es
      out float data[2];
      void main() { data[0] = .25; data[1] = .5; gl_Position = vec4(0.0); }";
    for input in [
        "in float data[3]; void main() { color = vec4(data[0]); }",
        "in float data; void main() { color = vec4(data); }",
        "in vec2 data[2]; void main() { color = vec4(data[0], 0.0, 1.0); }",
        "flat in float data[2]; void main() { color = vec4(data[0]); }",
        "in float data[2]; void main() { data[0] = .75; color = vec4(data[0]); }",
        "in float data[2]; void main() { color = vec4(data[2]); }",
    ] {
        let fragment = format!("#version 300 es\nprecision highp float;\nout vec4 color;\n{input}");
        assert!(compile_linked(vertex, &fragment).is_err(), "{fragment}");
    }
    assert!(
        compile_artifact(
            "#version 300 es\nin vec4 locations[2]; void main() { gl_Position = locations[0]; }",
            Vertex,
        )
        .is_err()
    );
    assert!(
        compile_artifact(
            "#version 300 es\nout vec4 locations[9]; void main() { gl_Position = vec4(0.0); }",
            Vertex,
        )
        .is_err()
    );
}

#[test]
fn legacy_arrays_and_matrix_columns_keep_their_location_layout() {
    compile_linked(
        "varying vec2 legacy[2]; void main() { legacy[0] = vec2(1.0); gl_Position = vec4(0.0); }",
        "precision mediump float; varying vec2 legacy[2]; void main() { gl_FragColor = vec4(legacy[0], 0.0, 1.0); }",
    ).unwrap();
    let matrix = compile_linked(
        "#version 300 es\nout mat2 values[2]; out float last;
        void main() { values[0] = mat2(1.0); values[1] = mat2(0.5); last = 1.0; gl_Position = vec4(0.0); }",
        "#version 300 es\nprecision mediump float;\nin float last; in mat2 values[2]; out vec4 color;
        void main() { int i = int(last); color = vec4(values[i][0], 0.0, 1.0); }",
    ).unwrap();
    assert_eq!(matrix.reflection.varyings[1].location, 4);
}
