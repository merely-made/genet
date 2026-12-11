// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{compile, compile_linked, parse_source};

const QUALIFIED_HELPER: &str = r#"
    float adjust(in highp vec3 v, const in float offset, float repeat) {
        v.y = v.x + offset;
        v[1]++;
        repeat *= 2.0;
        { float offset = 1.0; offset += 1.0; v.z += offset; }
        return v.y + repeat;
    }
"#;

#[test]
fn explicit_and_default_inputs_share_copy_in_semantics_in_both_versions() {
    for (header, output, color) in [
        ("", "", "gl_FragColor"),
        ("#version 300 es\n", "out vec4 color;", "color"),
    ] {
        let vertex = format!("{header}void main() {{ gl_Position = vec4(1.0); }}");
        let fragment = format!(
            "{header}precision highp float;\n{output}\n{QUALIFIED_HELPER}\n\
             void main() {{ vec3 original = vec3(0.25); \
             {color} = vec4(adjust(original, 0.5, original.x), original.xy, 1.0); }}"
        );
        let parsed = parse_source(&fragment).unwrap();
        let helper = parsed
            .decls
            .iter()
            .find_map(|decl| match decl {
                webgl_essl::ast::ExternalDecl::Function(f) if f.name == "adjust" => Some(f),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            helper.params.iter().map(|p| p.is_const).collect::<Vec<_>>(),
            [false, true, false]
        );
        let linked = compile_linked(&vertex, &fragment).unwrap();
        let module = naga::front::wgsl::parse_str(&linked.fragment_wgsl).unwrap();
        let function = module
            .functions
            .iter()
            .map(|(_, f)| f)
            .find(|function| function.arguments.len() == 3)
            .unwrap();
        // Two mutable arguments and the inner shadow are stored locally;
        // the caller's values are not passed as pointers.
        assert_eq!(function.local_variables.len(), 3);
        assert!(function.arguments.iter().all(|argument| {
            !matches!(
                module.types[argument.ty].inner,
                naga::TypeInner::Pointer { .. }
            )
        }));
    }
}

#[test]
fn const_input_is_read_only_but_not_a_shader_constant() {
    for body in [
        "x = 1.0; return x;",
        "x++; return x;",
        "const float k = x; return k;",
    ] {
        let source = format!(
            "float f(const in float x) {{ {body} }}\
             void main() {{ gl_Position = vec4(f(0.25)); }}"
        );
        assert!(compile(&source, Vertex).is_err(), "{source}");
    }
    let global_shadow = "#version 300 es\nprecision highp float; out vec4 color;
        void f(const in vec4 color) { color.x += 1.0; }
        void main() { color = vec4(0.0); f(color); }";
    assert!(compile(global_shadow, Fragment).is_err());

    let const_without_direction = "float f(const float x) { return x; }
        void main() { gl_Position = vec4(f(0.25)); }";
    compile(const_without_direction, Vertex).unwrap();
}

#[test]
fn malformed_or_unimplemented_parameter_directions_are_not_treated_as_inputs() {
    for qualifier in [
        "in in",
        "in const",
        "const const in",
        "out",
        "inout",
        "const out",
    ] {
        let vertex = format!(
            "float f({qualifier} float x) {{ return x; }}\
             void main() {{ gl_Position = vec4(f(0.25)); }}"
        );
        assert!(compile(&vertex, Vertex).is_err(), "{vertex}");
    }
}
