// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{
    CompileError, CompiledShader, FragmentWindow, ShaderExtensions, compile, compile_artifact,
    compile_artifact_with_extensions, compile_linked, link_compiled,
};

const VERTEX_300: &str = "#version 300 es\nvoid main() { gl_Position = vec4(0.0); }";
const EXT: &str = "#extension GL_OES_standard_derivatives : require\n";
const DERIVATIVE_100: &str = "precision mediump float;
    void main() { gl_FragColor = vec4(dFdx(gl_FragCoord.y)); }";

#[test]
fn derivative_extension_requires_context_and_directive_independently() {
    let macro_in_vertex =
        "#if !defined(GL_OES_standard_derivatives) || GL_OES_standard_derivatives != 1
        #error missing derivative macro
        #endif
        void main() { gl_Position = vec4(0.0); }";
    assert!(compile_artifact(macro_in_vertex, Vertex).is_err());
    let vertex = with_extension(macro_in_vertex, Vertex).unwrap();
    assert!(with_extension(&format!("#version 300 es\n{macro_in_vertex}"), Vertex).is_err());
    let required = format!("{EXT}{DERIVATIVE_100}");
    assert!(compile_artifact(&required, Fragment).is_err());
    assert!(with_extension(DERIVATIVE_100, Fragment).is_err());
    let fragment = with_extension(&required, Fragment).unwrap();
    let linked = link_compiled(&vertex, &fragment).unwrap();
    assert!(linked.fragment_wgsl.contains("dpdx("));
    assert_eq!(
        linked.fragment_window,
        FragmentWindow {
            y_scale: true,
            y_bias: true
        }
    );

    for behavior in ["enable", "warn", "disable"] {
        let source =
            format!("#extension GL_OES_standard_derivatives : {behavior}\n{DERIVATIVE_100}");
        let result = with_extension(&source, Fragment);
        if behavior == "disable" {
            assert!(result.is_err());
        } else {
            assert_eq!(
                result.unwrap().info_log().contains("WARNING:"),
                behavior == "warn"
            );
        }
    }
    assert!(
        with_extension(
            &format!("{EXT}#extension all : disable\n{DERIVATIVE_100}"),
            Fragment
        )
        .is_err()
    );
    assert!(
        with_extension(
            &format!("{EXT}void main() {{ gl_Position = vec4(dFdy(0.0)); }}"),
            Vertex
        )
        .is_err()
    );
}

#[test]
fn last_essl100_directive_applies_to_the_whole_shader() {
    let late_require = format!("{DERIVATIVE_100}\n{EXT}");
    assert!(compile_artifact(&late_require, Fragment).is_err());
    with_extension(&late_require, Fragment).unwrap();
    let late_warn = format!("{late_require}#extension all : warn\n");
    let warned = with_extension(&late_warn, Fragment).unwrap();
    assert!(
        warned
            .info_log()
            .contains("derivative uses GL_OES_standard_derivatives")
    );
    let override_warn = format!("{late_warn}{EXT}");
    let required = with_extension(&override_warn, Fragment).unwrap();
    assert!(!required.info_log().contains("WARNING:"));
    for invalid in [
        format!("{late_require}#extension GL_OES_standard_derivatives : disable\n"),
        format!(
            "#version 300 es\nprecision highp float;\n{EXT}out vec4 color; void main() {{ color = vec4(dFdy(1.0)); }}"
        ),
    ] {
        assert!(with_extension(&invalid, Fragment).is_err(), "{invalid}");
    }
}

#[test]
fn core_native_derivatives_use_checked_shapes_in_fragment_stage_only() {
    let expected = ["dpdx(", "dpdy(", "fwidth(", "@builtin(position)"];
    let source = "#version 300 es
        precision highp float; out vec4 color;
        vec4 gradient(vec2 a) { return vec4(dFdx(a), dFdy(a)); }
        void main() {
            vec3 width = fwidth(gl_FragCoord.xyz);
            color = gradient(gl_FragCoord.xy) + vec4(width, fwidth(gl_FragCoord.w));
        }";
    let linked = compile_linked(VERTEX_300, source).unwrap();
    for name in expected {
        assert!(linked.fragment_wgsl.contains(name), "missing {name}");
    }
    assert_eq!(
        linked.fragment_window,
        FragmentWindow {
            y_scale: true,
            y_bias: true
        }
    );
    let module = naga::front::wgsl::parse_str(&linked.fragment_wgsl).unwrap();
    assert_eq!(module.overrides.len(), 2);
    assert_eq!(linked.reflection.uniform_block_size, 0);

    for invalid in [
        "void main() { color = vec4(dFdx(1)); }",
        "void main() { color = vec4(dFdy(vec2(1.0), vec2(2.0)), 0.0, 1.0); }",
        "void main() { const float k = fwidth(1.0); color = vec4(k); }",
        "void main() { gl_FragCoord.y = 0.0; color = vec4(1.0); }",
        "void f(out vec4 v) { v = vec4(1.0); } void main() { f(gl_FragCoord); }",
    ] {
        let source = format!("#version 300 es\nprecision highp float; out vec4 color; {invalid}");
        assert!(compile(&source, Fragment).is_err(), "{source}");
    }
    for rhs in ["dFdy(1.0)", "gl_FragCoord.z"] {
        let vertex = format!("#version 300 es\nvoid main() {{ gl_Position = vec4({rhs}); }}");
        assert!(compile(&vertex, Vertex).is_err(), "{vertex}");
    }
}

#[test]
fn standalone_lowering_rejects_invalid_derivative_arguments() {
    for call in ["dFdy()", "dFdy(1)"] {
        let source = format!(
            "#version 300 es\nprecision highp float; out vec4 color; void main() {{ color = vec4({call}); }}"
        );
        let tu = webgl_essl::parse_source(&source).unwrap();
        assert!(webgl_essl::lower::lower_to_wgsl(&tu, Fragment).is_err());
    }
}

#[test]
fn fragment_coordinate_vector_equality_compares_every_component() {
    let fragment = "precision mediump float;
        varying vec2 target;
        void main() {
            bool at_target = floor(gl_FragCoord.xy) == target;
            bool differs = gl_FragCoord.xy != target;
            gl_FragColor = vec4(at_target ? 1.0 : 0.0, differs ? 1.0 : 0.0, 0.0, 1.0);
        }";
    let shader = compile(fragment, Fragment).unwrap();
    assert_eq!(shader.wgsl.matches("all(").count(), 2);
}

#[test]
fn only_relevant_fragment_pipeline_constants_are_emitted() {
    for (body, window) in [
        (
            "color = vec4(dFdx(1.0), fwidth(1.0), 0.0, 1.0);",
            FragmentWindow::default(),
        ),
        (
            "color = vec4(dFdy(1.0));",
            FragmentWindow {
                y_scale: true,
                y_bias: false,
            },
        ),
        (
            "color = gl_FragCoord; gl_FragDepth = gl_FragCoord.z;",
            FragmentWindow {
                y_scale: true,
                y_bias: true,
            },
        ),
    ] {
        let source = format!(
            "#version 300 es\nprecision highp float; out vec4 color; void main() {{ {body} }}"
        );
        let linked = compile_linked(VERTEX_300, &source).unwrap();
        assert_eq!(linked.fragment_window, window);
        for wgsl in std::iter::once(&linked.fragment_wgsl)
            .chain(linked.fragment_without_depth_wgsl.as_ref())
        {
            let module = naga::front::wgsl::parse_str(wgsl).unwrap();
            assert_eq!(
                module.overrides.len(),
                usize::from(window.y_scale) + usize::from(window.y_bias)
            );
        }
    }
}

fn with_extension(
    source: &str,
    stage: webgl_essl::validate::ShaderStage,
) -> Result<CompiledShader, CompileError> {
    compile_artifact_with_extensions(
        source,
        stage,
        Default::default(),
        None,
        ShaderExtensions {
            oes_standard_derivatives: true,
            ..Default::default()
        },
    )
}
