use webgl_essl::CompileError;
use webgl_essl::compile;
use webgl_essl::validate::ShaderStage;

#[test]
fn struct_decl_and_field_assign_then_read_lowers() {
    let src = r#"
precision mediump float;
struct Foo {
    float x;
    vec3 y;
};
void main() {
    Foo s;
    s.x = 1.0;
    s.y = vec3(0.25, 0.5, 0.75);
    gl_FragColor = vec4(s.y, s.x);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4") || r.wgsl.contains("struct"));
}

#[test]
fn two_structs_with_distinct_indices_lower() {
    let src = r#"
precision mediump float;
struct A { float x; };
struct B { vec3 y; };
void main() {
    A a;
    B b;
    a.x = 1.0;
    b.y = vec3(0.5);
    gl_FragColor = vec4(b.y, a.x);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn unknown_struct_field_is_a_typecheck_error() {
    let src = r#"
precision mediump float;
struct Foo { float x; };
void main() {
    Foo s;
    s.y = 1.0;
    gl_FragColor = vec4(s.x);
}
"#;
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    let msg = format!("{err:?}");
    assert!(
        matches!(err, CompileError::Check(_)) && msg.contains("UnknownStructField"),
        "expected UnknownStructField: {msg}"
    );
}

#[test]
fn assigning_wrong_type_to_struct_field_is_a_typecheck_error() {
    let src = r#"
precision mediump float;
struct Foo { float x; };
void main() {
    Foo s;
    s.x = vec3(0.0);
    gl_FragColor = vec4(s.x);
}
"#;
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    assert!(matches!(err, CompileError::Check(_)), "got: {err:?}");
}

#[test]
fn undeclared_struct_type_at_local_decl_fails_at_parse() {
    let src = r#"
precision mediump float;
void main() {
    Bar bar;
    gl_FragColor = vec4(0.0);
}
"#;
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    assert!(matches!(err, CompileError::Parse(_)), "got: {err:?}");
}

#[test]
fn struct_field_used_in_binary_op_lowers() {
    let src = r#"
precision mediump float;
struct Material {
    vec3 albedo;
    float roughness;
};
uniform float u_light;
void main() {
    Material mat;
    mat.albedo = vec3(0.5);
    mat.roughness = 0.75;
    vec3 c = mat.albedo * u_light * mat.roughness;
    gl_FragColor = vec4(c, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn struct_constructor_call_lowers() {
    let src = r#"
precision mediump float;
struct Foo { float x; vec3 y; };
void main() {
    Foo s = Foo(1.0, vec3(0.25, 0.5, 0.75));
    gl_FragColor = vec4(s.y, s.x);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn struct_constructor_with_uniform_args_lowers() {
    let src = r#"
precision mediump float;
struct Material { vec3 albedo; float roughness; };
uniform vec3 u_color;
uniform float u_r;
void main() {
    Material mat = Material(u_color, u_r);
    gl_FragColor = vec4(mat.albedo, mat.roughness);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn struct_constructor_with_wrong_args_is_a_typecheck_error() {
    let src = r#"
precision mediump float;
struct Foo { float x; vec3 y; };
void main() {
    Foo s = Foo(1.0);
    gl_FragColor = vec4(s.x);
}
"#;
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    let msg = format!("{err:?}");
    assert!(
        matches!(err, CompileError::Check(_)) && msg.contains("CallSignatureMismatch"),
        "expected CallSignatureMismatch: {msg}"
    );
}

#[test]
fn nested_struct_member_access_lowers() {
    let src = r#"
precision mediump float;
struct Inner { float x; };
struct Outer { Inner inner; };
void main() {
    Outer o;
    o.inner.x = 1.0;
    gl_FragColor = vec4(o.inner.x);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn three_level_nested_struct_member_access_lowers() {
    let src = r#"
precision mediump float;
struct Leaf { float v; };
struct Mid { Leaf inner; };
struct Outer { Mid mid; };
void main() {
    Outer o;
    o.mid.inner.v = 0.42;
    gl_FragColor = vec4(o.mid.inner.v);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}
