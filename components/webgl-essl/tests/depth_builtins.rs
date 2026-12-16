// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::lower::compile_capture;
use webgl_essl::reflect::UniformStorage;
use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{CompileError, compile, compile_artifact, compile_linked};

#[test]
fn depth_range_and_facing_use_real_stage_inputs_without_user_uniforms() {
    for (version, varying_out, varying_in, output, color) in [
        ("", "varying", "varying", "", "gl_FragColor"),
        ("#version 300 es\n", "out", "in", "out vec4 color;", "color"),
    ] {
        let vertex = format!(
            "{version}{varying_out} float near_value;
             void main() {{
                 near_value = gl_DepthRange.near;
                 gl_Position = vec4(0.0);
             }}"
        );
        let fragment = format!(
            "{version}precision highp float;
             {varying_in} float near_value;
             {output}
             float width(gl_DepthRangeParameters range) {{ return range.diff; }}
             void main() {{
                 {color} = vec4(near_value, gl_DepthRange.far, width(gl_DepthRange),
                                gl_FrontFacing ? 1.0 : 0.0);
             }}"
        );
        let linked = compile_linked(&vertex, &fragment).unwrap();
        assert!(linked.depth_range.vertex && linked.depth_range.fragment);
        assert_eq!(linked.reflection.uniform_block_size, 0);
        assert_eq!(
            linked
                .reflection
                .active_uniforms
                .iter()
                .map(|uniform| (uniform.name.as_str(), &uniform.storage))
                .collect::<Vec<_>>(),
            [
                ("gl_DepthRange.near", &UniformStorage::Builtin),
                ("gl_DepthRange.far", &UniformStorage::Builtin),
                ("gl_DepthRange.diff", &UniformStorage::Builtin),
            ]
        );
        for wgsl in [
            &linked.vertex_wgsl,
            &linked.image_vertex_wgsl,
            &linked.fragment_wgsl,
        ] {
            let module = naga::front::wgsl::parse_str(wgsl).unwrap();
            let ids: Vec<_> = module.overrides.iter().map(|(_, value)| value.id).collect();
            assert_eq!(ids, [Some(2), Some(3)]);
        }
        assert!(linked.fragment_wgsl.contains("@builtin(front_facing)"));

        if !version.is_empty() {
            let vertex = compile_artifact(&vertex, Vertex).unwrap();
            let fragment = compile_artifact(&fragment, Fragment).unwrap();
            let capture = compile_capture(&vertex, &fragment, &["near_value".into()]).unwrap();
            assert!(capture.depth_range);
            assert!(capture.wgsl.contains("@id(2)"));
            assert!(capture.wgsl.contains("@id(3)"));
        }
    }
}

#[test]
fn only_reachable_depth_range_fields_become_active_uniforms() {
    let vertex = "void main() { gl_Position = vec4(gl_DepthRange.near); }";
    let fragment = "precision highp float;
        float unused() { return gl_DepthRange.far; }
        void main() { gl_FragColor = vec4(gl_DepthRange.near, gl_DepthRange.diff, 0.0, 1.0); }";
    let linked = compile_linked(vertex, fragment).unwrap();
    assert_eq!(
        linked
            .reflection
            .active_uniforms
            .iter()
            .map(|uniform| uniform.name.as_str())
            .collect::<Vec<_>>(),
        ["gl_DepthRange.near", "gl_DepthRange.diff"]
    );
}

#[test]
fn depth_range_is_not_constant_or_writable_and_facing_is_fragment_only() {
    for version in ["", "#version 300 es\n"] {
        let vertex =
            format!("{version}void main() {{ gl_Position = vec4(gl_FrontFacing ? 1.0 : 0.0); }}");
        assert!(matches!(
            compile(&vertex, Vertex),
            Err(CompileError::Check(_))
        ));
        for (declarations, body) in [
            ("", "gl_DepthRange.near = 0.5;"),
            ("", "gl_FrontFacing = false;"),
            ("const float d = gl_DepthRange.near;", ""),
        ] {
            let fragment =
                format!("{version}precision highp float; {declarations} void main() {{ {body} }}");
            assert!(
                matches!(compile(&fragment, Fragment), Err(CompileError::Validate(_))),
                "{fragment}"
            );
        }
        let fragment = format!(
            "{version}precision highp float;
             void overwrite(out float v) {{ v = 0.0; }}
             void main() {{ overwrite(gl_DepthRange.far); }}"
        );
        assert!(matches!(
            compile(&fragment, Fragment),
            Err(CompileError::Check(_))
        ));
    }
}
