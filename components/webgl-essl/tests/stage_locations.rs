/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::validate::{ShaderStage, StageLocationLimits};
use webgl_essl::{
    compile, compile_artifact, compile_artifact_with_location_limits, compile_linked, link_compiled,
};

const VERTEX: &str = "#version 300 es
in mat2 basis;
in vec2 delta;
layout(location = 1) in vec2 anchored;
layout(location = 12) in vec2 high;
out vec2 uv;
void main() {
    uv = basis * anchored + delta + high;
    gl_Position = vec4(uv, 0., 1.);
}";

const FRAGMENT: &str = "#version 300 es
precision mediump float;
in vec2 uv;
layout(location = 3) out vec4 farColor;
layout(location = 0u) out vec4 nearColor;
void main() {
    farColor = vec4(uv, 0., 1.);
    nearColor = vec4(1.);
}";

#[test]
fn locations_match_for_single_stage_linked_wgsl_and_reflection() {
    let vertex = compile_artifact(VERTEX, ShaderStage::Vertex).unwrap();
    let fragment = compile_artifact(FRAGMENT, ShaderStage::Fragment).unwrap();
    let linked = link_compiled(&vertex, &fragment).unwrap();
    let direct = compile_linked(VERTEX, FRAGMENT).unwrap();
    assert_eq!(linked.reflection, direct.reflection);
    assert_eq!(
        linked
            .reflection
            .attributes
            .iter()
            .map(|attribute| (
                attribute.name.as_str(),
                attribute.location,
                attribute.explicit_location
            ))
            .collect::<Vec<_>>(),
        [
            ("basis", 2, false),
            ("delta", 0, false),
            ("anchored", 1, true),
            ("high", 12, true)
        ]
    );
    assert_eq!(
        linked
            .reflection
            .fragment_outputs
            .iter()
            .map(|output| (output.name.as_str(), output.location))
            .collect::<Vec<_>>(),
        [("farColor", 3), ("nearColor", 0)]
    );
    let standalone_vertex = compile(VERTEX, ShaderStage::Vertex).unwrap();
    let standalone_fragment = compile(FRAGMENT, ShaderStage::Fragment).unwrap();
    for wgsl in [
        &standalone_vertex.wgsl,
        &linked.vertex_wgsl,
        &linked.image_vertex_wgsl,
    ] {
        for location in [0, 1, 2, 3, 12] {
            assert!(wgsl.contains(&format!("@location({location})")), "{wgsl}");
        }
    }
    for wgsl in [&standalone_fragment.wgsl, &linked.fragment_wgsl] {
        assert!(wgsl.contains("@location(3)"), "{wgsl}");
        assert!(!wgsl.contains("@location(1)"), "{wgsl}");
    }
}

#[test]
fn rejects_overlapping_ranges_wrong_stage_invalid_grammar_and_device_limits() {
    let overlap = VERTEX.replace("in mat2 basis;", "layout(location = 0) in mat2 basis;");
    assert!(compile_artifact(&overlap, ShaderStage::Vertex).is_err());
    let overlap = FRAGMENT.replace("location = 3", "location = 0");
    assert!(compile_artifact(&overlap, ShaderStage::Fragment).is_err());
    for (stage, source) in [
        (ShaderStage::Vertex, VERTEX.replace("out vec2 uv;", "layout(location = 0) out vec2 uv;")),
        (ShaderStage::Fragment, FRAGMENT.replace("in vec2 uv;", "layout(location = 0) in vec2 uv;")),
        (ShaderStage::Fragment, FRAGMENT.replace("layout(location = 3) ", "")),
        (ShaderStage::Fragment, FRAGMENT.replace("location = 3", "location = -1")),
        (ShaderStage::Fragment, FRAGMENT.replace("location = 3", "location = 1 + 2")),
        (ShaderStage::Fragment, FRAGMENT.replace("location = 3", "location = 3, location = 4")),
        (ShaderStage::Fragment, FRAGMENT.replace("location = 3", "binding = 3")),
        (ShaderStage::Fragment, "precision mediump float; layout(location = 0) out vec4 color; void main(){ color = vec4(1.); }".into()),
    ] {
        assert!(compile_artifact(&source, stage).is_err(), "{source}");
    }
    let limits = StageLocationLimits {
        vertex_attributes: 12,
        fragment_outputs: 3,
    };
    assert!(compile_artifact_with_location_limits(VERTEX, ShaderStage::Vertex, limits).is_err());
    assert!(
        compile_artifact_with_location_limits(FRAGMENT, ShaderStage::Fragment, limits).is_err()
    );
}

#[test]
fn fragment_output_array_uses_consecutive_slots_and_constant_subscripts() {
    let fragment = "#version 300 es
        precision mediump float;
        layout(location = 2) out vec4 colors[2];
        layout(location = 0) out vec4 single;
        uniform bool stop;
        void main() {
            colors[0] = vec4(0.);
            const int one = 1;
            colors[one].rg = vec2(1.);
            colors[0].b += colors[one].r;
            if (stop) return;
            colors[one] += vec4(1.);
            single = vec4(0.);
        }";
    let vertex = "#version 300 es
        void main() { gl_Position = vec4(0., 0., 0., 1.); }";
    let linked = compile_linked(vertex, fragment).unwrap();
    assert_eq!(
        linked
            .reflection
            .fragment_outputs
            .iter()
            .map(|output| (output.name.as_str(), output.location, output.array_length))
            .collect::<Vec<_>>(),
        [("colors", 2, Some(2)), ("single", 0, None)]
    );
    assert!(linked.fragment_wgsl.contains("@location(2)"));
    assert!(linked.fragment_wgsl.contains("@location(3)"));
    assert!(!linked.fragment_wgsl.contains("@location(1)"));
    for invalid in [
        fragment.replace("location = 0", "location = 3"),
        fragment.replace("location = 2", "location = 7"),
        fragment.replace("const int one", "int one"),
        fragment.replace("colors[0] =", "colors[2] ="),
    ] {
        assert!(
            compile_artifact(&invalid, ShaderStage::Fragment).is_err(),
            "{invalid}"
        );
    }
}
