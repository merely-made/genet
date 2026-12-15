// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{compile_artifact, compile_linked, link_compiled};

#[test]
fn reserved_spellings_cannot_name_user_symbols() {
    for version in ["", "#version 300 es\n"] {
        for word in ["invariant", "double", "inline", "noinline"] {
            for decl in [
                format!("float {word};"),
                format!("float f(float {word}) {{return {word};}}"),
                format!("float {word}() {{return 1.;}}"),
                format!("struct {word} {{float f;}};"),
                format!("struct S {{float {word};}};"),
                format!("void f() {{struct {word} {{float f;}};}}"),
                format!("void f() {{float {word};}}"),
            ] {
                let source = format!("{version}{decl} void main() {{gl_Position=vec4(1.);}}");
                assert!(compile_artifact(&source, Vertex).is_err(), "{source}");
            }
            let legal = format!(
                "{version}uniform vec4 {word}Value; void main(){{gl_Position={word}Value;}}"
            );
            assert!(compile_artifact(&legal, Vertex).is_ok(), "{legal}");
        }
    }
}

#[test]
fn legacy_invariance_matches_per_shader_in_both_link_paths() {
    let fragment =
        "precision mediump float; invariant varying vec4 a,b; void main(){gl_FragColor=a+b;}";
    let vertex = "varying vec4 a,b; invariant a,b; void main(){a=b=gl_Position=vec4(1.);}";
    let fs = compile_artifact(fragment, Fragment).unwrap();
    for (src, matches) in [
        (vertex.to_owned(), true),
        (vertex.replace("invariant a,b;", "invariant b;"), false),
        (vertex.replace("invariant a,b;", ""), false),
        (
            format!(
                "#pragma STDGL invariant(all)\n{}",
                vertex.replace("invariant a,b;", "")
            ),
            true,
        ),
    ] {
        let vs = compile_artifact(&src, Vertex).unwrap();
        assert_eq!(link_compiled(&vs, &fs).is_ok(), matches, "{src}");
        assert_eq!(compile_linked(&src, fragment).is_ok(), matches, "{src}");
    }
    assert!(compile_linked(vertex, &fragment.replace("invariant ", "")).is_err());
}

#[test]
fn version_300_qualifies_outputs_only_and_keeps_position_invariant() {
    let fragment = "#version 300 es\nprecision mediump float; in vec4 a; invariant out vec4 c; void main(){c=a;}";
    for decl in [
        "invariant out vec4 a; invariant gl_Position;",
        "out vec4 a; invariant a,gl_Position;",
        "#pragma STDGL invariant (all)\nout vec4 a;",
    ] {
        let vertex = format!("#version 300 es\n{decl} void main(){{a=gl_Position=vec4(1.);}}");
        let pair = compile_linked(&vertex, fragment).unwrap();
        assert!(pair.vertex_wgsl.contains("@invariant"));
        assert!(pair.image_vertex_wgsl.contains("@invariant"));
    }
    let skipped = fragment.replace(
        "precision",
        "#if 0\n#pragma STDGL invariant(all)\n#endif\nprecision",
    );
    assert!(compile_artifact(&skipped, Fragment).is_ok());
    for bad in [
        fragment.replace("in vec4", "invariant in vec4"),
        fragment.replace("precision", "#pragma STDGL invariant(all)\nprecision"),
        fragment.replace("in vec4 a;", "in vec4 a; invariant a;"),
        fragment.replace("in vec4 a;", "in vec4 a; invariant gl_FragCoord;"),
    ] {
        assert!(compile_artifact(&bad, Fragment).is_err(), "{bad}");
    }
}

#[test]
fn invariance_requires_prior_declaration_and_precedes_use() {
    for bad in [
        "invariant a; varying vec4 a;",
        "uniform vec4 a; invariant a;",
        "attribute vec4 a; invariant a;",
        "invariant gl_FragColor;",
        "varying vec4 a; void f(){a=vec4(0.);} invariant a;",
        "void f(){gl_Position=vec4(1.);} invariant gl_Position;",
        "void f(){invariant gl_Position;}",
    ] {
        let src = format!("{bad} void main(){{gl_Position=vec4(1.);}}");
        assert!(compile_artifact(&src, Vertex).is_err(), "{src}");
    }
    let shadow = "varying vec4 a; void f(){vec4 a; a=vec4(0.);} invariant a; void main(){gl_Position=vec4(1.);}";
    assert!(compile_artifact(shadow, Vertex).is_ok());
    let fs =
        "precision mediump float; invariant gl_FragCoord; void main(){gl_FragColor=gl_FragCoord;}";
    let vs = "void main(){gl_Position=vec4(1.);}";
    assert!(compile_linked(vs, fs).is_err());
    assert!(compile_linked(&format!("invariant gl_Position; {vs}"), fs).is_ok());
}
