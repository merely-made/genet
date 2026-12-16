/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::ast::TypeKind;
use webgl_essl::check::TypeDiagnosticKind;
use webgl_essl::reflect::UniformStorage;
use webgl_essl::validate::ShaderStage;
use webgl_essl::{
    CompileError, LinkedCompileError, compile_artifact, compile_linked, link_compiled,
};

const VERTEX: &str = "#version 300 es\n
    in vec2 dormant;
    in vec2 live;
    in vec2 shadowed;
    out vec2 coordinate;
    uniform float shared;
    uniform float overload_only;
    uniform sampler2D unused_sampler;
    vec2 offset(float value) { return vec2(value * shared); }
    vec2 offset(vec2 value) { return value * overload_only + dormant; }
    void main() {
        vec2 shadowed = vec2(1.0);
        coordinate = live + offset(0.5);
        gl_Position = vec4(shadowed + coordinate, 0.0, 1.0);
    }";

const FRAGMENT: &str = "#version 300 es\n
    precision mediump float;
    in vec2 unmatched;
    in vec2 coordinate;
    layout(location = 0) out vec4 unused_color;
    layout(location = 1) out vec4 color;
    uniform float shared;
    uniform float disconnected;
    uniform sampler2D live_sampler;
    float never_called() { return unmatched.x * disconnected; }
    void main() {
        color = texture(live_sampler, coordinate) * shared;
    }";

#[test]
fn active_queries_share_emitted_storage_and_ignore_dormant_names() {
    let program = compile_linked(VERTEX, FRAGMENT).expect("unread fragment input need not match");
    let vertex = compile_artifact(VERTEX, ShaderStage::Vertex).expect("vertex");
    let fragment = compile_artifact(FRAGMENT, ShaderStage::Fragment).expect("fragment");
    let retained = link_compiled(&vertex, &fragment).expect("retained link");
    let reflection = &program.reflection;
    assert_eq!(*reflection, retained.reflection);

    assert_eq!(
        reflection.attributes.len(),
        3,
        "physical input layout is retained"
    );
    let [attribute] = reflection.active_attributes.as_slice() else {
        panic!("expected only the referenced, unshadowed attribute");
    };
    assert_eq!(
        (
            attribute.name.as_str(),
            attribute.kind,
            attribute.location,
            attribute.size
        ),
        ("live", TypeKind::Vec2, 1, 1)
    );

    assert_eq!(
        reflection.uniforms.len(),
        3,
        "physical uniform block is retained"
    );
    assert_eq!(
        reflection.samplers.len(),
        2,
        "physical sampler layout is retained"
    );
    let [uniform, sampler] = reflection.active_uniforms.as_slice() else {
        panic!("shared uniform and live sampler should be active");
    };
    assert_eq!(
        (
            uniform.name.as_str(),
            uniform.kind,
            uniform.size,
            uniform.array_length
        ),
        ("shared", TypeKind::Float, 1, None)
    );
    let physical = reflection
        .uniforms
        .iter()
        .find(|item| item.name == "shared")
        .unwrap();
    assert_eq!(
        uniform.storage,
        UniformStorage::Block {
            member_index: physical.member_index,
            byte_offset: physical.byte_offset,
            array_stride: None,
            matrix_stride: physical.matrix_stride,
        }
    );
    assert_eq!(
        (sampler.name.as_str(), sampler.kind, sampler.storage.clone()),
        (
            "live_sampler",
            TypeKind::Sampler2D,
            UniformStorage::Sampler { sampler_index: 1 }
        )
    );

    let [varying] = reflection.varyings.as_slice() else {
        panic!("only the referenced fragment varying links across stages");
    };
    assert_eq!(varying.name, "coordinate");
    let [output] = reflection.fragment_outputs.as_slice() else {
        panic!("only the written user-defined fragment output should be active");
    };
    assert_eq!((output.name.as_str(), output.location), ("color", 1));

    let emitted = naga::front::wgsl::parse_str(&program.fragment_wgsl).expect("emitted fragment");
    let args = &emitted.entry_points[0].function.arguments;
    assert_eq!(
        args.len(),
        1,
        "unread declaration must not be an actual fragment input"
    );
    assert!(matches!(
        args[0].binding,
        Some(naga::Binding::Location { location: 0, .. })
    ));
}

#[test]
fn reading_an_unmatched_fragment_input_is_a_link_error() {
    let fragment = FRAGMENT.replace(
        "texture(live_sampler, coordinate)",
        "texture(live_sampler, unmatched)",
    );
    assert!(matches!(
        compile_linked(VERTEX, &fragment),
        Err(LinkedCompileError::Link(_))
    ));
}

#[test]
fn builtin_fragment_output_is_not_a_user_binding() {
    let vertex = "void main() { gl_Position = vec4(0.0); }";
    for (body, written) in [
        ("gl_FragColor.rgb = vec3(1.0);", true),
        ("gl_FragData[0] = vec4(1.0);", true),
        ("discard;", false),
    ] {
        let fragment = format!("precision mediump float; void main() {{ {body} }}");
        let reflection = compile_linked(vertex, &fragment).expect("ESSL 100 program").reflection;
        assert!(reflection.fragment_outputs.is_empty());
        assert_eq!(reflection.legacy_color_output, written);
    }
}

#[test]
fn imported_integer_array_shader_has_real_array_storage_and_canonical_names() {
    let vertex =
        include_str!("../../../tests/wpt/webgl/tests/resources/intArrayUniformShader.vert");
    let fragment = include_str!("../../../tests/wpt/webgl/tests/resources/noopUniformShader.frag");
    let linked = compile_linked(vertex, fragment).expect("pinned resource shader pair");
    let uniforms = &linked.reflection.active_uniforms;
    assert_eq!(
        uniforms
            .iter()
            .map(|uniform| (
                uniform.name.as_str(),
                uniform.kind,
                uniform.size,
                uniform.array_length
            ))
            .collect::<Vec<_>>(),
        [
            ("ival", TypeKind::Int, 1, None),
            ("ival2[0]", TypeKind::Int, 2, Some(2))
        ]
    );
    let array = &linked.reflection.uniforms[1];
    assert_eq!(array.array_length, Some(2));
    assert_eq!(array.array_stride, Some(16));
    assert_eq!(array.byte_size, 32);
    assert_eq!(
        uniforms[1].storage,
        UniformStorage::Block {
            member_index: array.member_index,
            byte_offset: array.byte_offset,
            array_stride: array.array_stride,
            matrix_stride: None,
        }
    );
}

#[test]
fn array_activity_tracks_highest_used_index_and_dynamic_reads() {
    let vertex = "#version 300 es\n
        uniform float weights[4];
        uniform mat2 transforms[2];
        void main() { gl_Position = vec4(weights[0], transforms[1][0], 1.0); }";
    let fragment = "#version 300 es\n
        precision mediump float;
        uniform float weights[4];
        uniform vec2 single[1];
        uniform vec4 all_values[3];
        uniform int choice;
        out vec4 color;
        void main() { color = vec4(weights[2], single[0], 1.0) + all_values[choice]; }";
    let linked = compile_linked(vertex, fragment).expect("merged array uniforms");
    let uniforms = &linked.reflection.active_uniforms;
    let descriptor = |name, size, array| {
        let uniform = uniforms
            .iter()
            .find(|uniform| uniform.name == name)
            .unwrap();
        assert_eq!((uniform.size, uniform.array_length), (size, array));
        uniform
    };
    descriptor("weights[0]", 3, Some(4));
    descriptor("single[0]", 1, Some(1));
    descriptor("all_values[0]", 3, Some(3));
    let matrix = descriptor("transforms[0]", 2, Some(2));
    assert!(matches!(
        matrix.storage,
        UniformStorage::Block {
            array_stride: Some(16),
            matrix_stride: Some(8),
            ..
        }
    ));
}

#[test]
fn incompatible_array_lengths_and_constant_out_of_bounds_reads_do_not_link() {
    let vertex = "uniform float u[2]; void main() { gl_Position = vec4(u[0]); }";
    let fragment =
        "precision mediump float; uniform float u[3]; void main() { gl_FragColor = vec4(u[0]); }";
    assert!(matches!(
        compile_linked(vertex, fragment),
        Err(LinkedCompileError::Link(_))
    ));
    let outside = "uniform float u[2]; void main() { gl_Position = vec4(u[2]); }";
    assert!(compile_artifact(outside, ShaderStage::Vertex).is_err());
}

#[test]
fn nested_uniform_leaves_use_emitted_block_offsets_across_stages() {
    let vertex = "
        struct Inner { vec3 direction; float bias; };
        struct Material { int mode; Inner inner; mat2 transform; };
        uniform float before;
        uniform Material material;
        void main() { gl_Position = vec4(material.inner.direction * before, 1.0); }";
    let fragment = "
        precision mediump float;
        struct First { float unused; };
        struct Inner { vec3 direction; float bias; };
        struct Material { int mode; Inner inner; mat2 transform; };
        uniform Material material;
        float uncalled() { return float(material.mode); }
        void main() { gl_FragColor = vec4(material.transform[0], material.inner.bias, 1.0); }";
    let linked = compile_linked(vertex, fragment).expect("same struct with different AST indices");
    let vertex_shader = compile_artifact(vertex, ShaderStage::Vertex).expect("vertex");
    let fragment_shader = compile_artifact(fragment, ShaderStage::Fragment).expect("fragment");
    assert_eq!(
        linked.reflection,
        link_compiled(&vertex_shader, &fragment_shader)
            .unwrap()
            .reflection
    );
    let root = &linked.reflection.uniforms[1];
    assert_eq!(root.name, "material");
    assert!(matches!(root.kind, TypeKind::Struct(_)));
    assert_eq!(root.byte_offset, 16);
    assert_eq!(root.byte_size, 48);
    assert_eq!(linked.reflection.uniform_block_size, 64);
    let uniforms = &linked.reflection.active_uniforms;
    assert_eq!(uniforms.len(), 4, "an unreachable field is not active");
    for (uniform, (name, kind, start, matrix_stride)) in uniforms[1..].iter().zip([
        ("material.inner.direction", TypeKind::Vec3, 32, None),
        ("material.inner.bias", TypeKind::Float, 44, None),
        ("material.transform", TypeKind::Mat2, 48, Some(8)),
    ]) {
        assert_eq!(
            (uniform.name.as_str(), uniform.kind, uniform.size),
            (name, kind, 1)
        );
        assert_eq!(
            uniform.storage,
            UniformStorage::Block {
                member_index: root.member_index,
                byte_offset: start,
                array_stride: None,
                matrix_stride,
            }
        );
    }
    let mismatched = fragment
        .replace("float bias", "vec2 bias")
        .replace("inner.bias,", "inner.bias.x,");
    assert!(matches!(
        compile_linked(vertex, &mismatched),
        Err(LinkedCompileError::Link(_))
    ));
}

#[test]
fn passing_a_uniform_structure_activates_its_whole_value() {
    let vertex = "#version 300 es\n
        struct Transform { float scale; vec4 offset; };
        uniform Transform transform;
        vec4 apply(Transform value) { return value.offset * value.scale; }
        void main() { gl_Position = apply(transform); }";
    let fragment = "#version 300 es\n
        precision mediump float;
        out vec4 color;
        void main() { color = vec4(1.0); }";
    let linked = compile_linked(vertex, fragment).expect("whole uniform struct as value");
    assert_eq!(
        linked
            .reflection
            .active_uniforms
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["transform.scale", "transform.offset"]
    );
}

#[test]
fn webgl_structure_nesting_allows_four_levels() {
    let declarations = "
        struct First { float value; };
        struct Second { First first; };
        struct Third { Second second; };
        struct Fourth { Third third; };";
    for version in ["", "#version 300 es\n"] {
        let vertex = format!(
            "{version}{declarations} uniform Fourth nesting;
             void main() {{ gl_Position = vec4(nesting.third.second.first.value); }}"
        );
        compile_artifact(&vertex, ShaderStage::Vertex).expect("four-level struct");
        let invalid = format!(
            "{version}{declarations} struct Fifth {{ Fourth fourth; }};
             void main() {{ gl_Position = vec4(1.0); }}"
        );
        let Err(CompileError::Check(errors)) = compile_artifact(&invalid, ShaderStage::Vertex)
        else {
            panic!("five-level struct must fail WebGL type checking");
        };
        assert!(
            errors.iter().any(|error| error.kind
                == TypeDiagnosticKind::StructNestingTooDeep { depth: 5, limit: 4 })
        );
    }
}
