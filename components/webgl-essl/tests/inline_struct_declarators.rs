// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::ast::{ExternalDecl, TypeKind};
use webgl_essl::{compile_linked, parse_source};

#[test]
fn inline_struct_declarators_keep_the_type_indices_and_uniform_layout() {
    let vertex = "void main() { gl_Position = vec4(0.0); }";
    let fragment = r#"
        precision mediump float;
        struct { float unused; } anonymous;
        uniform struct Color { vec4 rgba; } primary, secondary, alternatives[2];
        void main() {
            Color value = Color(primary.rgba + secondary.rgba);
            gl_FragColor = value.rgba;
        }
    "#;
    let ast = parse_source(fragment).unwrap();
    let declarations: Vec<_> = ast
        .decls
        .iter()
        .filter_map(|decl| match decl {
            ExternalDecl::Global(global) => {
                Some((global.name.as_str(), global.ty.kind, global.array_length))
            },
            _ => None,
        })
        .collect();
    assert_eq!(
        declarations,
        [
            ("anonymous", TypeKind::Struct(0), None),
            ("primary", TypeKind::Struct(1), None),
            ("secondary", TypeKind::Struct(1), None),
            ("alternatives", TypeKind::Struct(1), Some(2)),
        ]
    );
    // The array bound is parsed, but struct uniform arrays are not lowered yet.
    let linked = compile_linked(vertex, &fragment.replace(", alternatives[2]", "")).unwrap();
    assert!(
        linked
            .reflection
            .active_uniforms
            .iter()
            .any(|uniform| uniform.name == "primary.rgba")
    );
    assert!(
        linked
            .reflection
            .active_uniforms
            .iter()
            .any(|uniform| uniform.name == "secondary.rgba")
    );
}

#[test]
fn exact_ogles_inline_struct_positives_compile_and_link() {
    let vertex =
        include_str!("../../../tests/wpt/webgl/tests/conformance/ogles/GL/default/default.vert");
    for fragment in [
        include_str!(
            "../../../tests/wpt/webgl/tests/conformance/ogles/GL/build/CorrectParseTest1_frag.frag"
        ),
        include_str!(
            "../../../tests/wpt/webgl/tests/conformance/ogles/GL/build/CorrectParseTest_frag.frag"
        ),
    ] {
        compile_linked(vertex, fragment).unwrap();
    }
}

#[test]
fn inline_struct_declares_globals_in_essl300_without_requiring_a_second_semicolon() {
    let source = "#version 300 es\nstruct S { float a; } first, second;\nvoid main() {}";
    parse_source(source).unwrap();
    let trailing_comma = source.replace("first, second", "first,");
    assert!(parse_source(&trailing_comma).is_err());
    let redeclaration = source.replace("void main()", "struct S { float duplicate; }; void main()");
    assert!(parse_source(&redeclaration).is_err());
}
