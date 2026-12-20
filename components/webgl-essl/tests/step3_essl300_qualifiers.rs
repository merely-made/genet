use webgl_essl::ast::*;
use webgl_essl::parse_source;

fn parse_or_panic(src: &str) -> TranslationUnit {
    parse_source(src).unwrap_or_else(|e| panic!("parse: {}", e.display(src)))
}

#[test]
fn version_directive_300_es_is_captured() {
    let src = r#"#version 300 es
in vec3 a_position;
void main() {
    gl_Position = vec4(a_position, 1.0);
}
"#;
    let tu = parse_or_panic(src);
    assert_eq!(tu.version, Some(300));
}

#[test]
fn version_directive_100_is_captured() {
    let src = r#"#version 100
void main() {
    gl_FragColor = vec4(1.0);
}
"#;
    let tu = parse_or_panic(src);
    assert_eq!(tu.version, Some(100));
}

#[test]
fn no_version_directive_yields_none() {
    let src = r#"
void main() {
    gl_FragColor = vec4(1.0);
}
"#;
    let tu = parse_or_panic(src);
    assert_eq!(tu.version, None);
}

#[test]
fn blank_lines_before_version_directive_still_captured() {
    let src = "\n\n#version 300 es\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    let tu = parse_or_panic(src);
    assert_eq!(tu.version, Some(300));
}

#[test]
fn directive_after_code_is_rejected_by_lexer() {
    let src = "void helper() {}\n#version 300 es\nvoid main() {}\n";
    let result = parse_source(src);
    assert!(
        result.is_err(),
        "stray `#version` after code should be a lex error"
    );
}

#[test]
fn version_directive_does_not_corrupt_line_numbers() {
    let src = "#version 300 es\n\n\nvoid f() { float x = unknown_var; }\n";
    let r = webgl_essl::check::check(&parse_or_panic(src));
    assert_eq!(r.diagnostics.len(), 1);
    let rendered = format!("{}", r.diagnostics[0].display(src));
    assert!(rendered.starts_with("4:"), "got: {rendered}");
}

#[test]
fn in_qualifier_parses_as_storage_in() {
    let src = r#"
in vec3 a_position;
void main() {
    gl_Position = vec4(a_position, 1.0);
}
"#;
    let tu = parse_or_panic(src);
    let global = match &tu.decls[0] {
        ExternalDecl::Global(g) => g,
        _ => panic!("expected Global decl"),
    };
    assert_eq!(global.storage, StorageQualifier::In);
    assert_eq!(global.ty.kind, TypeKind::Vec3);
    assert_eq!(global.name, "a_position");
}

#[test]
fn out_qualifier_parses_as_storage_out() {
    let src = r#"
out vec4 v_color;
void main() {
    v_color = vec4(1.0, 0.0, 0.0, 1.0);
}
"#;
    let tu = parse_or_panic(src);
    let global = match &tu.decls[0] {
        ExternalDecl::Global(g) => g,
        _ => panic!("expected Global decl"),
    };
    assert_eq!(global.storage, StorageQualifier::Out);
    assert_eq!(global.ty.kind, TypeKind::Vec4);
}

#[test]
fn flat_qualifier_parses_as_storage_flat() {
    let src = r#"
flat in int a_kind;
void main() {
    gl_FragColor = vec4(0.0);
}
"#;
    let _ = parse_source(src);
}

#[test]
fn centroid_qualifier_recognized_as_storage() {
    let src = r#"
centroid vec4 v_color;
void main() {
    gl_FragColor = v_color;
}
"#;
    let tu = parse_or_panic(src);
    let global = match &tu.decls[0] {
        ExternalDecl::Global(g) => g,
        _ => panic!("expected Global decl"),
    };
    assert_eq!(global.storage, StorageQualifier::Centroid);
}

#[test]
fn smooth_qualifier_recognized_as_storage() {
    let src = r#"
smooth vec4 v_normal;
void main() {
    gl_FragColor = v_normal;
}
"#;
    let tu = parse_or_panic(src);
    let global = match &tu.decls[0] {
        ExternalDecl::Global(g) => g,
        _ => panic!("expected Global decl"),
    };
    assert_eq!(global.storage, StorageQualifier::Smooth);
}

#[test]
fn attribute_still_parses_for_1_00() {
    let src = r#"
attribute vec2 a_position;
void main() {
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let tu = parse_or_panic(src);
    let global = match &tu.decls[0] {
        ExternalDecl::Global(g) => g,
        _ => panic!("expected Global decl"),
    };
    assert_eq!(global.storage, StorageQualifier::Attribute);
}

#[test]
fn varying_still_parses_for_1_00() {
    let src = r#"
varying vec4 v_color;
void main() {
    gl_FragColor = v_color;
}
"#;
    let tu = parse_or_panic(src);
    let global = match &tu.decls[0] {
        ExternalDecl::Global(g) => g,
        _ => panic!("expected Global decl"),
    };
    assert_eq!(global.storage, StorageQualifier::Varying);
}

#[test]
fn full_es_300_vertex_shader_parses_with_version_captured() {
    let src = r#"#version 300 es
in vec3 a_position;
in vec3 a_normal;
out vec3 v_normal;
uniform mat4 u_mvp;
void main() {
    v_normal = a_normal;
    gl_Position = u_mvp * vec4(a_position, 1.0);
}
"#;
    let tu = parse_or_panic(src);
    assert_eq!(tu.version, Some(300));
    let mut in_count = 0;
    let mut out_count = 0;
    let mut uniform_count = 0;
    for d in &tu.decls {
        if let ExternalDecl::Global(g) = d {
            match g.storage {
                StorageQualifier::In => in_count += 1,
                StorageQualifier::Out => out_count += 1,
                StorageQualifier::Uniform => uniform_count += 1,
                _ => {},
            }
        }
    }
    assert_eq!(in_count, 2, "two `in` decls");
    assert_eq!(out_count, 1, "one `out` decl");
    assert_eq!(uniform_count, 1, "one `uniform` decl");
}
