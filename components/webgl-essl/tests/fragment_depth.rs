// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{compile, compile_artifact, compile_linked, link_compiled};

const VERTEX: &str = "#version 300 es\nvoid main() { gl_Position = vec4(0.0); }";

#[test]
fn depth_writing_linked_shaders_supply_real_and_depthless_outputs() {
    let fragment = r#"#version 300 es
        precision highp float;
        uniform float written;
        layout(location=0) out vec4 color;
        void write_depth() { gl_FragDepth = written; }
        void main() {
            write_depth();
            if (gl_FragDepth > 0.5) { discard; }
            color = vec4(gl_FragDepth);
        }
    "#;
    let source_result = compile_linked(VERTEX, fragment).unwrap();
    let vertex = compile_artifact(VERTEX, Vertex).unwrap();
    let fragment = compile_artifact(fragment, Fragment).unwrap();
    let artifact_result = link_compiled(&vertex, &fragment).unwrap();
    for linked in [source_result, artifact_result] {
        let depthless = linked.fragment_without_depth_wgsl.as_ref().unwrap();
        assert!(linked.fragment_wgsl.contains("@builtin(frag_depth)"));
        assert!(!depthless.contains("@builtin(frag_depth)"));
        for wgsl in [&linked.fragment_wgsl, depthless] {
            assert!(wgsl.contains("var<private> gl_FragDepth"));
            assert!(wgsl.contains("discard"));
            assert!(wgsl.contains("@location(0)"));
            let module = naga::front::wgsl::parse_str(wgsl).unwrap();
            assert!(module.entry_points[0].early_depth_test.is_none());
            assert!(module.global_variables.iter().any(|(_, variable)| {
                variable
                    .binding
                    .as_ref()
                    .is_some_and(|binding| binding.group == 0 && binding.binding == 0)
            }));
        }
    }
}

#[test]
fn depthless_and_depth_only_shaders_do_not_invent_color_outputs() {
    let only_depth = "#version 300 es\nvoid main() { gl_FragDepth = 0.4; }";
    let linked = compile_linked(VERTEX, only_depth).unwrap();
    assert!(linked.fragment_wgsl.contains("@builtin(frag_depth)"));
    assert!(!linked.fragment_wgsl.contains("@location("));
    assert!(
        !linked
            .fragment_without_depth_wgsl
            .unwrap()
            .contains("@location(")
    );

    let read_only = "#version 300 es\nprecision mediump float; out vec4 color; \
                     void main() { color = vec4(gl_FragDepth); }";
    let linked = compile_linked(VERTEX, read_only).unwrap();
    assert!(!linked.fragment_wgsl.contains("@builtin(frag_depth)"));
    assert!(linked.fragment_without_depth_wgsl.is_none());

    let no_depth = "#version 300 es\nprecision mediump float; out vec4 color; \
                    void main() { color = vec4(1.0); }";
    let linked = compile_linked(VERTEX, no_depth).unwrap();
    assert!(!linked.fragment_wgsl.contains("gl_FragDepth"));
    assert!(linked.fragment_without_depth_wgsl.is_none());
}

#[test]
fn fragment_depth_is_a_scalar_core_fragment_builtin_only_in_essl300() {
    let essl_100 = "precision mediump float; void main() { gl_FragDepth = 0.5; }";
    assert!(compile(essl_100, Fragment).is_err());
    let vertex = "#version 300 es\nvoid main() { gl_FragDepth = 0.5; gl_Position = vec4(0.0); }";
    assert!(compile(vertex, Vertex).is_err());
    for rhs in [
        "gl_FragDepthEXT = 0.5;",
        "gl_FragDepth = vec2(0.5);",
        "gl_FragDepth = 1;",
    ] {
        let source = format!("#version 300 es\nprecision mediump float; void main() {{ {rhs} }}");
        assert!(compile(&source, Fragment).is_err(), "{source}");
    }
}

#[test]
fn extension_depth_uses_the_native_and_depthless_variants() {
    let vertex = compile_artifact("void main() { gl_Position = vec4(0.0); }", Vertex).unwrap();
    for directive in ["enable", "require", "warn"] {
        let source = format!(
            "#extension GL_EXT_frag_depth : {directive}\n\
             precision mediump float;\n\
             #define DEPTH gl_FragDepthEXT\n\
             void main() {{ DEPTH = 0.25; gl_FragColor = vec4(DEPTH); }}"
        );
        assert!(compile_artifact(&source, Fragment).is_err());
        let fragment = compile_with_frag_depth_ext(&source, Fragment).unwrap();
        assert_eq!(
            fragment.info_log().contains("WARNING:"),
            directive == "warn"
        );
        let linked = link_compiled(&vertex, &fragment).unwrap();
        let raster = naga::front::wgsl::parse_str(&linked.fragment_wgsl).unwrap();
        assert!(raster.entry_points[0].early_depth_test.is_none());
        assert!(linked.fragment_wgsl.contains("@builtin(frag_depth)"));
        let depthless = linked.fragment_without_depth_wgsl.unwrap();
        assert!(!depthless.contains("@builtin(frag_depth)"));
        assert!(depthless.contains("gl_FragDepthEXT"));
    }
}

#[test]
fn extension_macro_is_context_scoped_but_naming_depth_needs_the_directive() {
    let source = "#if !defined(GL_EXT_frag_depth) || GL_EXT_frag_depth != 1\n\
        #error missing fragment depth macro\n\
        #endif\n\
        void main() { gl_Position = vec4(0.0); }";
    assert!(compile_artifact(source, Vertex).is_err());
    compile_with_frag_depth_ext(source, Vertex).unwrap();
    assert!(compile_with_frag_depth_ext(&format!("#version 300 es\n{source}"), Vertex).is_err());

    let use_depth = "precision mediump float; void main() { gl_FragDepthEXT = 0.25; }";
    for prefix in [
        "",
        "#extension GL_EXT_frag_depth : enable\n#extension all : disable\n",
        "#extension GL_EXT_frag_depth : disable\n",
        "#version 300 es\n#extension GL_EXT_frag_depth : enable\n",
        "precision mediump float;\n#extension GL_EXT_frag_depth : disable\n",
    ] {
        assert!(compile_with_frag_depth_ext(&format!("{prefix}{use_depth}"), Fragment).is_err());
    }
    assert!(
        compile_with_frag_depth_ext(
            "#extension GL_EXT_frag_depth : require\nvoid main() { gl_FragDepthEXT = 0.25; }",
            Vertex,
        )
        .is_err()
    );
    let late = format!("{use_depth}\n#extension GL_EXT_frag_depth : require");
    compile_with_frag_depth_ext(&late, Fragment).unwrap();
    let unsupported_enable = compile_artifact(
        "#extension GL_EXT_frag_depth : enable\nvoid main() { gl_Position = vec4(0.0); }",
        Vertex,
    )
    .unwrap();
    assert!(unsupported_enable.info_log().contains("WARNING:"));
}

fn compile_with_frag_depth_ext(
    source: &str,
    stage: webgl_essl::validate::ShaderStage,
) -> Result<webgl_essl::CompiledShader, webgl_essl::CompileError> {
    webgl_essl::compile_artifact_with_extensions(
        source,
        stage,
        Default::default(),
        None,
        webgl_essl::ShaderExtensions {
            ext_frag_depth: true,
            ..Default::default()
        },
    )
}
