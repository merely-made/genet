use webgl_essl::validate::ShaderStage;
use webgl_essl::{CompileError, compile};

#[test]
fn mat4_varying_in_vertex_column_splits_and_lowers() {
    let src = "attribute vec3 a_position;\n\
               varying mat4 v_xform;\n\
               uniform mat4 u_base;\n\
               void main() {\n\
                   v_xform = u_base;\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
    assert!(r.wgsl.contains("location(3)"));
}

#[test]
fn mat4_varying_in_fragment_assembles_from_column_inputs() {
    let src = "precision mediump float;\n\
               varying mat4 v_xform;\n\
               uniform vec4 u_p;\n\
               void main() {\n\
                   gl_FragColor = v_xform * u_p;\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
    assert!(r.wgsl.contains("location(3)"));
}

#[test]
fn two_varyings_of_different_widths_lower_with_two_locations() {
    let src = "attribute vec4 a_position;\n\
               varying vec2 v_uv;\n\
               varying vec3 v_color;\n\
               void main() {\n\
                   v_uv = vec2(0.0, 0.0);\n\
                   v_color = vec3(1.0, 1.0, 1.0);\n\
                   gl_Position = a_position;\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
    assert!(r.wgsl.contains("location(1)"));
}

#[test]
fn forward_user_function_with_a_prototype_lowers() {
    let src = "precision mediump float;\n\
               float callee(float);\n\
               float caller(float x) { return callee(x); }\n\
               float callee(float x) { return x * 2.0; }\n\
               void main() {\n\
                   gl_FragColor = vec4(caller(0.5));\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn overloaded_user_functions_dispatch_by_arg_types() {
    let src = "precision mediump float;\n\
               float helper(float x) { return x * 2.0; }\n\
               float helper(vec2 v) { return v.x + v.y; }\n\
               void main() {\n\
                   gl_FragColor = vec4(helper(0.25));\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn overloaded_user_functions_vec_arg_picks_the_vec_overload() {
    let src = "precision mediump float;\n\
               float helper(float x) { return x * 2.0; }\n\
               float helper(vec2 v) { return v.x + v.y; }\n\
               uniform vec2 u_v;\n\
               void main() {\n\
                   gl_FragColor = vec4(helper(u_v));\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn multi_statement_user_function_body_lowers() {
    let src = "precision mediump float;\n\
               float helper(float x) {\n\
                   float t = x * 2.0;\n\
                   return t;\n\
               }\n\
               void main() {\n\
                   gl_FragColor = vec4(helper(0.5));\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn bool_typed_user_function_parameter_lowers() {
    let src = "precision mediump float;\n\
               float pick(bool b) { return 1.0; }\n\
               void main() {\n\
                   gl_FragColor = vec4(pick(true));\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn void_user_function_called_as_statement_lowers() {
    let src = "attribute vec2 a_position;\n\
               void noop() {}\n\
               void main() {\n\
                   noop();\n\
                   gl_Position = vec4(a_position, 0.0, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
}

#[test]
fn stpq_swizzle_set_on_vec4_uniform_lowers() {
    let src = "precision mediump float;\n\
               uniform vec4 u_coord;\n\
               void main() {\n\
                   gl_FragColor = u_coord.stpq;\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn mixed_set_swizzle_xrs_does_not_lower() {
    let src = "precision mediump float;\n\
               uniform vec4 u_color;\n\
               void main() {\n\
                   gl_FragColor = vec4(u_color.xrs, 1.0);\n\
               }\n";
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    assert!(matches!(err, CompileError::Check(_)), "got: {err:?}");
}

#[test]
fn repeat_component_swizzle_xxxx_lowers_as_broadcast() {
    let src = "precision mediump float;\n\
               uniform vec4 u_color;\n\
               void main() {\n\
                   gl_FragColor = u_color.xxxx;\n\
               }\n";
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}

#[test]
fn write_side_single_component_lhs_swizzle_lowers() {
    let src = "attribute vec3 a_position;\n\
               varying vec3 v_color;\n\
               void main() {\n\
                   v_color.x = 1.0;\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
}

#[test]
fn write_side_multi_component_contiguous_lhs_swizzle_lowers() {
    let src = "attribute vec3 a_position;\n\
               varying vec3 v_color;\n\
               void main() {\n\
                   v_color.xy = vec2(0.5, 0.25);\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
}

#[test]
fn write_side_reordered_lhs_swizzle_lowers() {
    let src = "attribute vec3 a_position;\n\
               varying vec3 v_color;\n\
               void main() {\n\
                   v_color.yx = vec2(0.7, 0.3);\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("location(0)"));
}

#[test]
fn write_side_repeated_component_lhs_swizzle_rejected() {
    let src = "attribute vec3 a_position;\n\
               varying vec3 v_color;\n\
               void main() {\n\
                   v_color.xx = vec2(0.5, 0.5);\n\
                   gl_Position = vec4(a_position, 1.0);\n\
               }\n";
    let err = compile(src, ShaderStage::Vertex).unwrap_err();
    assert!(
        matches!(err, CompileError::Check(_) | CompileError::Lower(_)),
        "got: {err:?}"
    );
}

#[test]
fn out_of_bounds_swizzle_z_on_vec2_does_not_lower() {
    let src = "precision mediump float;\n\
               uniform vec2 u_uv;\n\
               void main() {\n\
                   gl_FragColor = vec4(u_uv.z, 0.0, 0.0, 1.0);\n\
               }\n";
    let err = compile(src, ShaderStage::Fragment).unwrap_err();
    assert!(matches!(err, CompileError::Check(_)), "got: {err:?}");
}
