// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{CompileError, compile, compile_artifact, compile_linked, link_compiled};

#[test]
fn declaration_lists_and_constant_global_bounds_share_types_and_reflected_layout() {
    let vertex = "attribute vec2 p; varying float v;
        const int base = 1, width = base + 2;
        uniform float weight[width], other[width - 1];
        void main() { gl_Position = vec4(p, 0., 1.); v = weight[2] + other[1]; }";
    let fragment = "precision highp float; varying float v;
        void main() { gl_FragColor = vec4(v); }";
    let linked = compile_linked(vertex, fragment).unwrap();
    let vs = compile_artifact(vertex, Vertex).unwrap();
    let fs = compile_artifact(fragment, Fragment).unwrap();
    assert_eq!(
        linked.reflection,
        link_compiled(&vs, &fs).unwrap().reflection
    );
    assert_eq!(
        linked
            .reflection
            .active_uniforms
            .iter()
            .map(|u| (u.name.as_str(), u.size, u.array_length))
            .collect::<Vec<_>>(),
        [("weight[0]", 3, Some(3)), ("other[0]", 2, Some(2))]
    );
    for invalid in [
        "uniform int runtime; uniform float a[runtime];",
        "uniform float a[later]; const int later = 2;",
        "const float n = 2.0; uniform float a[n];",
        "const int n = 0; uniform float a[n];",
        "uniform int runtime; uniform float a[true ? 2 : runtime];",
    ] {
        let source = format!("{invalid} void main() {{ gl_Position=vec4(0.); }}");
        assert!(compile(&source, Vertex).is_err(), "{source}");
    }
}

#[test]
fn comma_sequences_are_ordered_values_and_only_legacy_constant_expressions() {
    let legacy = "precision highp float;
        const vec2 result = (vec2(.1,.2), vec2(.3,.4));
        void main() { gl_FragColor = vec4(result, 0., 1.); }";
    let numeric = legacy.replace("(vec2(.1,.2), vec2(.3,.4))", "vec2(.3,.4)");
    assert_eq!(
        compile(legacy, Fragment).unwrap().wgsl,
        compile(&numeric, Fragment).unwrap().wgsl
    );
    let core = "#version 300 es
        precision highp float;
        out vec4 color;
        void main() {
            int x=0;
            int y = (x=2, x+=3, x);
            bool even = y==5 ? (x+=3, x==8) : false;
            color = even ? vec4(0.,1.,0.,1.) : vec4(1.,0.,0.,1.);
        }";
    assert!(compile(core, Fragment).is_ok());
    let invalid = core.replace("int y = (x=2, x+=3, x);", "const int y=(2,5);");
    assert!(matches!(
        compile(&invalid, Fragment),
        Err(CompileError::Validate(_))
    ));
}

#[test]
fn local_struct_types_remain_nominal_and_lexical_through_lowering() {
    let source = "struct A { float f; };
        void main() {
            A outer = A(1.0);
            {
                const struct TypeOnly { vec2 foo; };
                const struct A { TypeOnly nest; } inner = A(TypeOnly(vec2(2.0)));
                outer.f += inner.nest.foo.x;
            }
            gl_Position = vec4(A(outer.f).f);
        }";
    assert!(compile(source, Vertex).is_ok());
    assert!(
        compile(
            &source.replace("outer.f += inner.nest.foo.x;", "outer = inner;"),
            Vertex
        )
        .is_err()
    );
    assert!(
        compile(
            &source.replace("A(outer.f).f", "TypeOnly(vec2(1.)).foo.x"),
            Vertex
        )
        .is_err()
    );
    let matrix = "#version 300 es
        void main() { mat2x3 m=mat2x3(2.); mat2x3 n=-m; gl_Position=vec4(n[1],1.); }";
    assert!(compile(matrix, Vertex).is_ok());
    let shadowing = "struct S { float f; }; void main() { S S = S(1.); gl_Position=vec4(S.f); }";
    assert!(compile(shadowing, Vertex).is_ok());
    let hidden_constructor = shadowing.replace("vec4(S.f)", "vec4(S(2.).f)");
    assert!(compile(&hidden_constructor, Vertex).is_err());
    let conflicting_names =
        "void main() { float S = 1.; struct S { float f; }; gl_Position=vec4(S); }";
    assert!(compile(conflicting_names, Vertex).is_err());
}
