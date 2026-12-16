// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::lower::compile_capture;
use webgl_essl::validate::ShaderStage;
use webgl_essl::{compile_artifact, compile_linked};

fn assert_private(wgsl: &str, name: &str, initialized: bool) {
    let module = naga::front::wgsl::parse_str(wgsl).unwrap();
    let variable = module
        .global_variables
        .iter()
        .map(|(_, variable)| variable)
        .find(|variable| variable.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing `{name}` in {wgsl}"));
    assert_eq!(variable.space, naga::AddressSpace::Private);
    assert!(variable.binding.is_none());
    assert_eq!(variable.init.is_some(), initialized);
}

#[test]
fn mutable_globals_keep_typed_storage_across_shader_functions() {
    let vertex = "void main() { gl_Position = vec4(0.0); }";
    let fragment = r#"
        precision mediump float;
        const float seed = 0.25;
        highp float working = seed, gain = seed * 2.0;
        vec2 samples[2];
        struct Acc { vec2 components; } accumulator = Acc(vec2(seed));
        void step_value() {
            working += gain;
            samples[1] = vec2(working, gain);
            accumulator.components.yx += samples[1];
        }
        void main() {
            step_value();
            {
                float gain = 0.0;
                gain += 0.5;
            }
            gl_FragColor = vec4(accumulator.components, working, 1.0);
        }
    "#;
    let linked = compile_linked(vertex, fragment).unwrap();
    assert_private(&linked.fragment_wgsl, "working", true);
    assert_private(&linked.fragment_wgsl, "gain", true);
    assert_private(&linked.fragment_wgsl, "accumulator", true);
    // Naga may express an unspecified initial value as explicit zero.
    assert!(linked.fragment_wgsl.contains("var<private> samples"));
    assert!(linked.reflection.active_uniforms.is_empty());
}

#[test]
fn raster_and_capture_share_one_invocations_private_store() {
    let vertex = r#"#version 300 es
        float scratch_value = 0.25;
        out float captured;
        void advance() { scratch_value += 0.5; }
        void main() {
            advance();
            captured = scratch_value;
            gl_Position = vec4(scratch_value);
        }
    "#;
    let fragment = "#version 300 es\nprecision mediump float; out vec4 color; \
                    void main() { color = vec4(0.0); }";
    let linked = compile_linked(vertex, fragment).unwrap();
    assert_private(&linked.vertex_wgsl, "scratch_value", true);
    assert_private(&linked.image_vertex_wgsl, "scratch_value", true);
    let vertex = compile_artifact(vertex, ShaderStage::Vertex).unwrap();
    let fragment = compile_artifact(fragment, ShaderStage::Fragment).unwrap();
    let capture = compile_capture(&vertex, &fragment, &["captured".into()]).unwrap();
    assert_eq!(capture.varyings[0].name, "captured");
    assert!(capture.wgsl.contains("@compute"));
    assert_private(&capture.wgsl, "scratch_value", true);
}

#[test]
fn nonconstant_global_initializers_and_writes_to_immutable_storage_fail() {
    for source in [
        "uniform float seed; float v = seed; void main() {}",
        "float seed = 1.0; float v = seed; void main() {}",
        "float f() { return 1.0; } float v = f(); void main() {}",
        "float v = true; void main() {}",
        "float v = 1.0, v = 2.0; void main() {}",
        "uniform float u; void main() { u = 1.0; }",
        "const float c = 1.0; void main() { c = 0.0; }",
    ] {
        let source = format!("precision mediump float; {source}");
        assert!(
            compile_artifact(&source, ShaderStage::Fragment).is_err(),
            "{source}"
        );
    }
}
