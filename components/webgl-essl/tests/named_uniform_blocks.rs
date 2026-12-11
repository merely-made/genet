/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::lower::compile_capture;
use webgl_essl::validate::ShaderStage;
use webgl_essl::{compile_artifact, compile_linked, link_compiled};

const VERTEX: &str = "#version 300 es
void main() { gl_Position = vec4(0., 0., 0., 1.); }";

#[test]
fn declared_block_uses_std140_offsets_and_the_same_binding_in_both_stages() {
    let declaration = "layout(std140) uniform Scene {
        float amount;
        mat2 transform;
        layout(row_major) mat2x3 rows;
        vec3 tint;
        float alpha;
    }";
    let vertex = format!(
        "#version 300 es
        {declaration} a;
        out float sampleValue;
        void main() {{
            sampleValue = a.amount + a.transform[0][1] + a.rows[1][2];
            gl_Position = vec4(sampleValue, 0., 0., 1.);
        }}"
    );
    let fragment = format!(
        "#version 300 es
        precision highp float;
        {declaration} b;
        in float sampleValue;
        out vec4 color;
        uniform float exposure;
        void main() {{ color = vec4(b.tint, b.alpha * exposure + sampleValue); }}"
    );
    let linked = compile_linked(&vertex, &fragment).unwrap();
    let [block] = linked.reflection.uniform_blocks.as_slice() else {
        panic!("expected one shared uniform block");
    };
    assert_eq!(block.name, "Scene");
    assert_eq!(block.byte_size, 112);
    assert_eq!(block.uniform_indices, [1, 2, 3, 4, 5]);
    assert!(block.referenced_by_vertex && block.referenced_by_fragment);
    assert_eq!(
        linked
            .reflection
            .block_uniforms
            .iter()
            .map(|uniform| (
                uniform.name.as_str(),
                uniform.byte_offset,
                uniform.matrix_stride,
                uniform.row_major
            ))
            .collect::<Vec<_>>(),
        [
            ("Scene.amount", 0, None, false),
            ("Scene.transform", 16, Some(16), false),
            ("Scene.rows", 48, Some(16), true),
            ("Scene.tint", 96, None, false),
            ("Scene.alpha", 108, None, false)
        ]
    );
    for wgsl in [
        &linked.vertex_wgsl,
        &linked.fragment_wgsl,
        &linked.image_vertex_wgsl,
    ] {
        assert!(wgsl.contains("@group(0) @binding(1)"), "{wgsl}");
        assert!(wgsl.contains("array<vec4<u32>, 7>"), "{wgsl}");
    }
    let vertex = compile_artifact(&vertex, ShaderStage::Vertex).unwrap();
    let fragment = compile_artifact(&fragment, ShaderStage::Fragment).unwrap();
    let from_artifacts = link_compiled(&vertex, &fragment).unwrap();
    assert_eq!(from_artifacts.reflection, linked.reflection);
    let capture = compile_capture(&vertex, &fragment, &["sampleValue".to_owned()]).unwrap();
    assert!(capture.wgsl.contains("@group(0) @binding(1)"));
}

#[test]
fn block_arrays_and_arrays_of_structs_have_distinct_backing_and_canonical_names() {
    let fragment = "#version 300 es
        precision mediump float;
        struct Light { vec3 color; float intensity; };
        const int lightCount = 2;
        uniform Lighting { Light lights[lightCount]; } data[2];
        out vec4 color;
        float intensity(Light light) { return light.intensity; }
        void main() {
            const int second = lightCount - 1;
            float brightness = intensity(data[second].lights[1]) + intensity(data[0].lights[0]);
            color = vec4(data[0].lights[1].color * brightness, 1.);
        }";
    let linked = compile_linked(VERTEX, fragment).unwrap();
    let blocks = &linked.reflection.uniform_blocks;
    assert_eq!(
        blocks
            .iter()
            .map(|block| (block.name.as_str(), block.shader_binding, block.byte_size))
            .collect::<Vec<_>>(),
        [("Lighting[0]", 1, 32), ("Lighting[1]", 2, 32)]
    );
    assert_eq!(blocks[0].uniform_indices, blocks[1].uniform_indices);
    assert_eq!(
        linked
            .reflection
            .block_uniforms
            .iter()
            .map(|uniform| (uniform.name.as_str(), uniform.byte_offset))
            .collect::<Vec<_>>(),
        [
            ("Lighting.lights[0].color", 0),
            ("Lighting.lights[0].intensity", 12),
            ("Lighting.lights[1].color", 16),
            ("Lighting.lights[1].intensity", 28),
        ]
    );
}

#[test]
fn arrays_in_struct_values_stay_indexable_after_the_uniform_load() {
    let fragment = "#version 300 es
        precision highp float;
        struct Light { vec4 color[3]; };
        const int count = 2;
        layout(std140) uniform LightData { Light lights[count]; };
        uniform int component;
        out vec4 color;
        vec4 sampleLight(Light light, int index) { return light.color[index]; }
        void main() {
            vec4 total = vec4(0.);
            for (int i = 0; i < count; ++i) { total += sampleLight(lights[i], component); }
            color = total;
        }";
    let linked = compile_linked(VERTEX, fragment).unwrap();
    let [block] = linked.reflection.uniform_blocks.as_slice() else {
        panic!("expected the block backing the lights");
    };
    assert_eq!(block.byte_size, 96);
    assert_eq!(
        linked
            .reflection
            .block_uniforms
            .iter()
            .map(|uniform| (
                uniform.name.as_str(),
                uniform.byte_offset,
                uniform.size,
                uniform.array_stride
            ))
            .collect::<Vec<_>>(),
        [
            ("lights[0].color[0]", 0, 3, Some(16)),
            ("lights[1].color[0]", 48, 3, Some(16))
        ]
    );
}

#[test]
fn block_mismatches_and_non_webgl_layouts_fail() {
    let vs = "#version 300 es
        layout(row_major) uniform A { mediump vec4 value; };
        void main() { gl_Position = value; }";
    let fs = "#version 300 es
        layout(std140, row_major) uniform A { mediump vec4 value; };
        out mediump vec4 color;
        void main() { color = value; }";
    compile_linked(vs, fs).expect("std140 is the default");
    for mismatch in [
        fs.replace("row_major", "column_major"),
        fs.replace("mediump vec4 value", "highp vec4 value"),
        fs.replace("vec4 value;", "vec4 second; mediump vec4 value;"),
    ] {
        assert!(compile_linked(vs, &mismatch).is_err(), "{mismatch}");
    }
    for invalid in [
        fs.replace("std140", "packed"),
        fs.replace("std140", "shared"),
        fs.replace("#version 300 es", "#version 100"),
    ] {
        assert!(
            compile_artifact(&invalid, ShaderStage::Fragment).is_err(),
            "{invalid}"
        );
    }
}
