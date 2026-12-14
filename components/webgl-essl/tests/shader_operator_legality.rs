// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::check::TypeDiagnosticKind;
use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{CompileError, compile_artifact, link_compiled};

const MODERN: &str = "#version 300 es\n";

fn shader(version: &str, expr: &str) -> String {
    format!(
        "{version}precision mediump float;
        struct Plain {{ bool value; }};
        struct Inner {{ bool items[2]; }};
        struct Outer {{ Inner inner; }};
        void f() {{}}
        void main() {{
            float a[2], b[2]; Plain p, q; Inner i, j; Outer x, y;
            {expr};
        }}"
    )
}

fn assert_forbidden(version: &str, expr: &str, operator: &'static str) {
    let Err(CompileError::Check(diagnostics)) = compile_artifact(&shader(version, expr), Fragment)
    else {
        panic!("expected a type check error for {version} {expr}");
    };
    assert!(
        diagnostics
            .iter()
            .any(|error| error.kind == TypeDiagnosticKind::InvalidOperatorOperand { operator }),
        "{expr}: {diagnostics:?}"
    );
}

#[test]
fn ternary_branches_must_not_be_arrays_or_contain_arrays() {
    for version in ["", MODERN] {
        for expr in [
            "true ? a : b",
            "true ? i : j",
            "true ? x : y",
            "true ? i.items : j.items",
            "true ? x.inner : y.inner",
        ] {
            assert_forbidden(version, expr, "?:");
        }
    }
}

#[test]
fn symbolic_member_extent_does_not_hide_an_array_in_a_nested_struct() {
    for version in ["", MODERN] {
        let source = format!(
            "{version}precision mediump float;
             const int N = 2;
             struct Inner {{ bool items[N]; }};
             struct Outer {{ Inner member; }};
             void main() {{ Outer a, b; bool value = true ? a.member.items[0] : b.member.items[1]; }}"
        );
        compile_artifact(&source, Fragment).unwrap();
        let invalid = source.replace(
            "bool value = true ? a.member.items[0] : b.member.items[1]",
            "Outer value = true ? a : b",
        );
        assert!(matches!(
            compile_artifact(&invalid, Fragment),
            Err(CompileError::Check(errors)) if errors.iter().any(|error|
                error.kind == TypeDiagnosticKind::InvalidOperatorOperand { operator: "?:" })
        ));
    }
}

#[test]
fn modern_operators_check_void_and_every_sequence_operand() {
    assert_forbidden(MODERN, "true ? f() : f()", "?:");
    for expr in [
        "(true, a)",
        "(a, true)",
        "(true, i)",
        "(true, x, 1.)",
        "(f(), f())",
        "(1., f())",
        "(f(), 1.)",
    ] {
        assert_forbidden(MODERN, expr, ",");
    }
}

#[test]
fn valid_comma_and_ternary_operands_link() {
    for version in ["", MODERN] {
        let vertex = compile_artifact(
            &format!("{version}void main() {{ gl_Position=vec4(1.); }}"),
            Vertex,
        )
        .unwrap();
        for expr in [
            "Plain result = true ? p : q",
            "float value = true ? a[0] : b[1]",
            "bool value = (a[1] = 1., i.items[0], x.inner.items[1])",
            "float value = (true, a[0])",
        ] {
            let fragment = compile_artifact(&shader(version, expr), Fragment)
                .unwrap_or_else(|e| panic!("{version} {expr}: {e:?}"));
            link_compiled(&vertex, &fragment).unwrap();
        }
    }
}
