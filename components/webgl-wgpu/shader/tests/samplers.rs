/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;

#[test]
fn canonical_pair_lowers_texture_sampler_at_bindings_one_and_two() {
    let vertex = r#"
attribute vec2 a_position;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_texture;
void main() {
    gl_FragColor = texture2D(u_texture, v_uv);
}
"#;

    let translated =
        translate_canonical_essl_pair(vertex, fragment).expect("texture sampler pair translates");
    assert!(translated.vertex_wgsl.contains("@location(1)"));
    assert!(translated.fragment_wgsl.contains("@group(0)"));
    // Uniform Block reserves @binding(0); image binds at (1),
    // sampler at (2).
    assert!(translated.fragment_wgsl.contains("@binding(1)"));
    assert!(translated.fragment_wgsl.contains("@binding(2)"));
    assert_eq!(
        translated.reflection.attributes,
        vec![
            VertexAttributeReflection {
                name: "a_position".to_string(),
                location: 0,
                kind: VertexAttributeKind::Float32x2,
            },
            VertexAttributeReflection {
                name: "a_uv".to_string(),
                location: 1,
                kind: VertexAttributeKind::Float32x2,
            },
        ]
    );
    assert_eq!(
        translated.reflection.samplers,
        vec![SamplerReflection {
            stages: [false, true],
            name: "u_texture".to_string(),
            image_binding: 1,
            sampler_binding: 2,
            kind: webgl_essl::ast::SamplerType {
                dimension: webgl_essl::ast::SamplerDimension::D2,
                class: webgl_essl::ast::SamplerClass::Float,
            },
        }]
    );
}

#[test]
fn integer_state_binding_is_shared_across_stages_and_images_stay_distinct() {
    let vertex = r#"#version 300 es
uniform highp usampler2D v;
void main() { gl_Position = vec4(texture(v, vec2(0.))); }"#;
    let fragment = r#"#version 300 es
precision highp float;
uniform highp isampler2D f;
out vec4 result;
void main() { result = vec4(texture(f, vec2(0.))); }"#;
    let translated = translate_canonical_essl_pair(vertex, fragment).unwrap();
    let samplers = &translated.reflection.samplers;
    assert_eq!(samplers.len(), 2);
    assert_eq!(samplers[0].stages, [true, false]);
    assert_eq!(samplers[1].stages, [false, true]);
    assert_ne!(samplers[0].image_binding, samplers[1].image_binding);
    assert_eq!(samplers[0].sampler_binding, samplers[1].sampler_binding);
    let table = format!("@binding({})", samplers[0].sampler_binding);
    assert!(translated.vertex_wgsl.contains(&table));
    assert!(translated.fragment_wgsl.contains(&table));
}
