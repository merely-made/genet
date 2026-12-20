use webgl_essl::CompileError;
use webgl_essl::compile;
use webgl_essl::parse_source;
use webgl_essl::validate::{ShaderStage, WebGlDiagnosticKind, validate};

#[test]
fn mat4_then_vec4_varying_places_vec4_at_location_four() {
    let src = "attribute vec3 a_position;\n\
               varying mat4 v_xform;\n\
               varying vec4 v_color;\n\
               uniform mat4 u_m;\n\
               uniform vec4 u_c;\n\
               void main() {\n\
                   v_xform = u_m;\n\
                   v_color = u_c;\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let wgsl = compile(src, ShaderStage::Vertex).expect("compile").wgsl;
    assert!(wgsl.contains("location(0)"), "wgsl: {wgsl}");
    assert!(wgsl.contains("location(3)"), "wgsl: {wgsl}");
    assert!(wgsl.contains("location(4)"), "wgsl: {wgsl}");
}

#[test]
fn r13_mat4_plus_four_vec4_varyings_exactly_at_the_limit() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               varying vec4 v0;\n\
               varying vec4 v1;\n\
               varying vec4 v2;\n\
               varying vec4 v3;\n\
               void main() {\n\
                   v_xform = mat4(1.0); v0 = vec4(0.0); v1 = vec4(0.0); v2 = vec4(0.0); v3 = vec4(0.0);\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let tu = parse_source(src).unwrap_or_else(|e| panic!("parse: {}", e.display(src)));
    let r = validate(&tu, src, ShaderStage::Vertex);
    let r13_varying = r.errors.iter().any(|d| {
        matches!(
            &d.kind,
            WebGlDiagnosticKind::PackingLimitExceeded { class, .. } if *class == "varying"
        )
    });
    assert!(
        !r13_varying,
        "8 slots should be exactly at limit, not over: {:#?}",
        r.errors
    );
}

#[test]
fn r13_mat4_plus_five_vec4_varyings_overshoots_by_one() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               varying vec4 v0;\n\
               varying vec4 v1;\n\
               varying vec4 v2;\n\
               varying vec4 v3;\n\
               varying vec4 v4;\n\
               void main() {\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let tu = parse_source(src).unwrap_or_else(|e| panic!("parse: {}", e.display(src)));
    let r = validate(&tu, src, ShaderStage::Vertex);
    let r13_varying = r
        .errors
        .iter()
        .filter(|d| {
            matches!(
                &d.kind,
                WebGlDiagnosticKind::PackingLimitExceeded { class, .. } if *class == "varying"
            )
        })
        .count();
    assert_eq!(r13_varying, 1, "9 slots should overshoot: {:#?}", r.errors);
}

#[test]
fn gl_position_carries_builtin_position_decoration_in_wgsl() {
    let src = "attribute vec3 a_position;\n\
               void main() {\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let wgsl = compile(src, ShaderStage::Vertex).expect("compile").wgsl;
    assert!(wgsl.contains("@builtin(position)"), "wgsl: {wgsl}");
}

#[test]
fn first_varying_still_takes_location_zero_alongside_gl_position() {
    let src = "attribute vec3 a_position;\n\
               varying vec3 v_color;\n\
               void main() {\n\
                   v_color = vec3(1.0);\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let wgsl = compile(src, ShaderStage::Vertex).expect("compile").wgsl;
    assert!(wgsl.contains("@builtin(position)"), "wgsl: {wgsl}");
    assert!(wgsl.contains("location(0)"), "wgsl: {wgsl}");
    assert!(
        !wgsl.contains("@location(0) @builtin"),
        "gl_Position should not double-decorate: {wgsl}"
    );
}

#[test]
fn typecheck_error_on_mat4_varying_names_the_matrix_kind_not_the_column() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   v_xform = mat4(1.0);\n\
                   gl_Position = vec4(a, 1.0) + v_xform;\n\
               }\n";
    let err = compile(src, ShaderStage::Vertex).unwrap_err();
    let msg = format!("{err:?}");
    assert!(
        msg.contains("Mat4"),
        "matrix kind should appear in the diagnostic: {msg}"
    );
}

#[test]
fn synthetic_column_identifier_is_not_in_essl_scope() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   v_xform = mat4(1.0);\n\
                   gl_Position = vec4(v_xform_col0);\n\
               }\n";
    let err = compile(src, ShaderStage::Vertex).unwrap_err();
    let msg = format!("{err:?}");
    assert!(
        msg.contains("UnknownIdentifier") && msg.contains("v_xform_col0"),
        "should be an UnknownIdentifier on the synthetic name: {msg}"
    );
}

#[test]
fn dot_field_on_matrix_is_a_typecheck_invalid_swizzle() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   v_xform.x = vec4(1.0);\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let err = compile(src, ShaderStage::Vertex).unwrap_err();
    let msg = format!("{err:?}");
    assert!(matches!(err, CompileError::Check(_)), "got: {err:?}");
    assert!(
        msg.contains("InvalidSwizzle") && msg.contains("Mat4"),
        "should be InvalidSwizzle on Mat4: {msg}"
    );
}

#[test]
fn compound_assign_on_matrix_output_with_uniform_rhs_lowers() {
    let src = "attribute vec3 a;\n\
               uniform mat4 u_delta;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   v_xform = u_delta;\n\
                   v_xform += u_delta;\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
    assert!(r.wgsl.contains("location(3)"));
}

#[test]
fn scalar_arg_matrix_constructor_lowers() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   v_xform = mat4(1.0);\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
    assert!(r.wgsl.contains("location(3)"));
}

#[test]
fn mat3_with_non_unit_scalar_constructor_lowers() {
    let src = "precision mediump float;\n\
               uniform vec3 v;\n\
               void main() {\n\
                   mat3 m = mat3(2.5);\n\
                   gl_FragColor = vec4(m * v, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn matrix_index_rhs_lowers() {
    let src = "precision mediump float;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   gl_FragColor = v_xform[0];\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn matrix_index_lhs_writes_to_column_var() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               uniform vec4 u_col;\n\
               void main() {\n\
                   v_xform[2] = u_col;\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(2)"));
}

#[test]
fn mat_times_vec_is_the_supported_matrix_use_in_lower() {
    let src = "precision mediump float;\n\
               varying mat4 v_xform;\n\
               uniform vec4 u_p;\n\
               void main() {\n\
                   gl_FragColor = v_xform * u_p;\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn matrix_varying_cannot_be_assigned_a_vector() {
    let src = "attribute vec3 a;\n\
               varying mat4 v_xform;\n\
               void main() {\n\
                   v_xform = vec4(0.0);\n\
                   gl_Position = vec4(a, 1.0);\n\
               }\n";
    let err = compile(src, ShaderStage::Vertex).unwrap_err();
    assert!(matches!(err, CompileError::Check(_)), "got: {err:?}");
}
