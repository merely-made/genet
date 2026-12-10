/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::ast::TypeKind;
use webgl_essl::reflect::UniformStorage;
use webgl_essl::validate::ShaderStage;
use webgl_essl::{LinkedCompileError, compile_artifact, compile_linked, link_compiled};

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
    out vec4 unused_color;
    out vec4 color;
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
    let result = compile_linked(
        "void main() { gl_Position = vec4(0.0); }",
        "precision mediump float; void main() { gl_FragColor = vec4(1.0); }",
    )
    .expect("ESSL 100 program");
    assert!(result.reflection.fragment_outputs.is_empty());
}
