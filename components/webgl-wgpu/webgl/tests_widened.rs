use super::test_support::{make_context, make_context_with_depth};
use super::*;
use crate::CANONICAL_TRIANGLE_VERTEX_SHADER;

#[test]
fn reflection_carries_full_attribute_list_in_source_order() {
    let mut context = make_context(8, 8);
    let vertex = r#"
attribute vec3 a_position;
attribute vec3 a_normal;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_position + a_normal * 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying vec2 v_uv;
void main() {
    gl_FragColor = vec4(v_uv, 0.0, 1.0);
}
"#;
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("widened-attribute program links");

    assert_eq!(context.get_attrib_location(program, "a_position"), 0);
    assert_eq!(context.get_attrib_location(program, "a_normal"), 1);
    assert_eq!(context.get_attrib_location(program, "a_uv"), 2);
    assert_eq!(context.get_attrib_location(program, "missing"), -1);
}

#[test]
fn mat4_uniform_block_layout_reserves_64_bytes() {
    let mut context = make_context(8, 8);
    let vertex = r#"
attribute vec3 a_position;
uniform mat4 u_mvp;
void main() {
    gl_Position = u_mvp * vec4(a_position, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
void main() {
    gl_FragColor = vec4(1.0);
}
"#;
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("mat4 uniform program links");
    context.use_program(Some(program));

    let location = context
        .get_uniform_location(program, "u_mvp")
        .expect("u_mvp uniform location");
    let identity: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    context.uniform_matrix4fv(location, &identity);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn multi_uniform_block_packs_mat4_then_vec3() {
    let mut context = make_context(8, 8);
    let vertex = r#"
attribute vec3 a_position;
uniform mat4 u_mvp;
void main() {
    gl_Position = u_mvp * vec4(a_position, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
uniform vec3 u_tint;
void main() {
    gl_FragColor = vec4(u_tint, 1.0);
}
"#;
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("multi-uniform program links");
    context.use_program(Some(program));

    let mvp_loc = context
        .get_uniform_location(program, "u_mvp")
        .expect("u_mvp location");
    let tint_loc = context
        .get_uniform_location(program, "u_tint")
        .expect("u_tint location");
    context.uniform_matrix4fv(
        mvp_loc,
        &[
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ],
    );
    context.uniform3f(tint_loc, 0.25, 0.5, 0.75);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn vec3_attribute_draws_into_render_target() {
    let mut context = make_context(32, 32);
    let vertex = r#"
attribute vec3 a_position;
void main() {
    gl_Position = vec4(a_position, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
void main() {
    gl_FragColor = vec4(0.0, 1.0, 1.0, 1.0);
}
"#;
    context.clear(wgpu::Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("vec3-attribute program links");
    context.use_program(Some(program));
    let location = context.get_attrib_location(program, "a_position");
    assert_eq!(location, 0);

    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.0, 0.8, -0.8, 0.0, 0.0, 0.8, 0.0],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 3, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center read");
    assert_eq!(&center[0..4], &[0, 255, 255, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn raster_clips_against_webgl_near_and_far_planes() {
    let mut context = make_context_with_depth(8, 8);
    let input = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(input));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-2.0, -2.0, 6.0, -2.0, -2.0, 6.0],
        BufferUsage::StaticDraw,
    );

    for (varying, assign, color) in [
        ("", "", "vec4(0.0, 1.0, 0.0, 1.0)"),
        (
            "varying vec4 tint;",
            "tint = vec4(0.0, 1.0, 0.0, 1.0);",
            "tint",
        ),
    ] {
        let vertex = format!(
            "attribute vec2 xy; uniform float z; {varying}
             void main() {{ gl_Position = vec4(xy, z, 2.0); {assign} }}"
        );
        let fragment = format!(
            "precision mediump float; {varying}
             void main() {{ gl_FragColor = {color}; }}"
        );
        let program = context
            .create_program_from_essl(&vertex, &fragment)
            .expect("program");
        context.use_program(Some(program));
        let xy = context.get_attrib_location(program, "xy") as u32;
        context.vertex_attrib_pointer_f32(xy, 2, false, 0, 0);
        context.enable_vertex_attrib_array(xy);
        let depth = context.get_uniform_location(program, "z").expect("clip Z");
        for (z, expected) in [
            (-2.5, [255, 0, 0, 255]),
            (-1.5, [0, 255, 0, 255]),
            (1.5, [0, 255, 0, 255]),
            (2.5, [255, 0, 0, 255]),
        ] {
            context.clear(wgpu::Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            });
            context.uniform1f(depth, z);
            context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
            let center = context.read_pixels(4, 4, 1, 1).expect("pixel");
            assert_eq!(center, expected, "clip Z {z} with w=2 and {varying:?}");
        }
    }
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn mvp_matrix_drives_3d_triangle() {
    let mut context = make_context(32, 32);
    let vertex = r#"
attribute vec3 a_position;
uniform mat4 u_mvp;
void main() {
    gl_Position = u_mvp * vec4(a_position, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
void main() {
    gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
"#;
    context.clear(wgpu::Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("MVP program links");
    context.use_program(Some(program));

    let mvp_loc = context
        .get_uniform_location(program, "u_mvp")
        .expect("u_mvp location");
    let identity: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    context.uniform_matrix4fv(mvp_loc, &identity);
    assert_eq!(context.get_error(), WebGlError::NoError);

    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.0, 0.8, -0.8, 0.0, 0.0, 0.8, 0.0],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 3, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center read");
    assert_eq!(&center[0..4], &[0, 255, 0, 255]);
    let corner = context.read_pixels(0, 0, 1, 1).expect("corner read");
    assert_eq!(&corner[0..4], &[255, 0, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn varying_vec3_passes_uniform_color_through_to_fragment() {
    let mut context = make_context(32, 32);
    let vertex = r#"
attribute vec2 a_position;
attribute vec3 a_color;
varying vec3 v_color;
void main() {
    v_color = a_color;
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying vec3 v_color;
void main() {
    gl_FragColor = vec4(v_color, 1.0);
}
"#;
    context.clear(wgpu::Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("varying-vec3 program links");
    context.use_program(Some(program));
    let position_location = context.get_attrib_location(program, "a_position") as u32;
    let color_location = context.get_attrib_location(program, "a_color") as u32;
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[
            -0.8, -0.8, 0.0, 1.0, 1.0, 0.8, -0.8, 0.0, 1.0, 1.0, 0.0, 0.8, 0.0, 1.0, 1.0,
        ],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(position_location);
    context.vertex_attrib_pointer_f32(position_location, 2, false, 20, 0);
    context.enable_vertex_attrib_array(color_location);
    context.vertex_attrib_pointer_f32(color_location, 3, false, 20, 8);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center read");
    assert_eq!(&center[0..4], &[0, 255, 255, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn varying_float_passes_uniform_intensity_through_to_fragment() {
    let mut context = make_context(32, 32);
    let vertex = r#"
attribute vec2 a_position;
attribute float a_intensity;
varying float v_intensity;
void main() {
    v_intensity = a_intensity;
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying float v_intensity;
void main() {
    gl_FragColor = vec4(v_intensity, v_intensity, v_intensity, 1.0);
}
"#;
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("varying-float program links");
    context.use_program(Some(program));
    let position_location = context.get_attrib_location(program, "a_position") as u32;
    let intensity_location = context.get_attrib_location(program, "a_intensity") as u32;
    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 1.0, 0.8, -0.8, 1.0, 0.0, 0.8, 1.0],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(position_location);
    context.vertex_attrib_pointer_f32(position_location, 2, false, 12, 0);
    context.enable_vertex_attrib_array(intensity_location);
    context.vertex_attrib_pointer_f32(intensity_location, 1, false, 12, 8);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center read");
    assert_eq!(&center[0..4], &[255, 255, 255, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn lit_triangle_uses_varying_normal_and_uniform_light() {
    let vertex_source = r#"
attribute vec2 a_position;
attribute vec3 a_normal;
varying vec3 v_normal;
void main() {
    v_normal = a_normal;
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment_source = r#"
precision mediump float;
varying vec3 v_normal;
uniform vec3 u_light_dir;
void main() {
    float intensity = max(dot(normalize(v_normal), u_light_dir), 0.0);
    gl_FragColor = vec4(vec3(intensity), 1.0);
}
"#;
    {
        let mut context = make_context(32, 32);
        context.clear(wgpu::Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        });
        let program = context
            .create_program_from_essl(vertex_source, fragment_source)
            .expect("lit program A");
        context.use_program(Some(program));
        let pos = context.get_attrib_location(program, "a_position") as u32;
        let nor = context.get_attrib_location(program, "a_normal") as u32;
        let light = context
            .get_uniform_location(program, "u_light_dir")
            .expect("u_light_dir location A");
        context.uniform3f(light, 0.0, 0.0, 1.0);
        let vertices = context.create_buffer();
        context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
        context.buffer_data_f32(
            BufferTarget::ArrayBuffer,
            &[
                -0.8, -0.8, 0.0, 0.0, 1.0, 0.8, -0.8, 0.0, 0.0, 1.0, 0.0, 0.8, 0.0, 0.0, 1.0,
            ],
            BufferUsage::StaticDraw,
        );
        context.enable_vertex_attrib_array(pos);
        context.vertex_attrib_pointer_f32(pos, 2, false, 20, 0);
        context.enable_vertex_attrib_array(nor);
        context.vertex_attrib_pointer_f32(nor, 3, false, 20, 8);
        context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

        let center = context.read_pixels(16, 16, 1, 1).expect("center A");
        assert_eq!(&center[0..4], &[255, 255, 255, 255]);
        assert_eq!(context.get_error(), WebGlError::NoError);
    }

    {
        let mut context = make_context(32, 32);
        context.clear(wgpu::Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        });
        let program = context
            .create_program_from_essl(vertex_source, fragment_source)
            .expect("lit program B");
        context.use_program(Some(program));
        let pos = context.get_attrib_location(program, "a_position") as u32;
        let nor = context.get_attrib_location(program, "a_normal") as u32;
        let light = context
            .get_uniform_location(program, "u_light_dir")
            .expect("u_light_dir location B");
        context.uniform3f(light, 1.0, 0.0, 0.0);
        let vertices = context.create_buffer();
        context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
        context.buffer_data_f32(
            BufferTarget::ArrayBuffer,
            &[
                -0.8, -0.8, 0.0, 0.0, 1.0, 0.8, -0.8, 0.0, 0.0, 1.0, 0.0, 0.8, 0.0, 0.0, 1.0,
            ],
            BufferUsage::StaticDraw,
        );
        context.enable_vertex_attrib_array(pos);
        context.vertex_attrib_pointer_f32(pos, 2, false, 20, 0);
        context.enable_vertex_attrib_array(nor);
        context.vertex_attrib_pointer_f32(nor, 3, false, 20, 8);
        context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

        let center = context.read_pixels(16, 16, 1, 1).expect("center B");
        assert_eq!(&center[0..4], &[0, 0, 0, 255]);
        assert_eq!(context.get_error(), WebGlError::NoError);
    }
}

#[test]
fn depth_test_occludes_back_triangle_drawn_before_front() {
    let vertex = r#"
attribute vec3 a_position;
void main() {
    gl_Position = vec4(a_position, 1.0);
}
"#;
    let red_fragment = r#"
precision mediump float;
void main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }
"#;
    let green_fragment = r#"
precision mediump float;
void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }
"#;
    let mut context = make_context_with_depth(32, 32);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });
    context.set_depth_test_enabled(true);
    context.set_depth_func(DepthFunc::Less);
    context.set_clear_depth(1.0);
    context.clear_depth_buffer();

    let red = context
        .create_program_from_essl(vertex, red_fragment)
        .expect("red program");
    let green = context
        .create_program_from_essl(vertex, green_fragment)
        .expect("green program");

    let front_vertices = context.create_buffer();
    let back_vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(front_vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.0, 0.8, -0.8, 0.0, 0.0, 0.8, 0.0],
        BufferUsage::StaticDraw,
    );
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(back_vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, 0.8, -0.8, 0.8, 0.0, 0.8, 0.8],
        BufferUsage::StaticDraw,
    );

    context.use_program(Some(red));
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(front_vertices));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 3, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    context.use_program(Some(green));
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(back_vertices));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 3, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center");
    assert_eq!(&center[0..4], &[255, 0, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn depth_test_disabled_lets_last_drawn_overwrite() {
    let vertex = r#"
attribute vec3 a_position;
void main() {
    gl_Position = vec4(a_position, 1.0);
}
"#;
    let red_fragment = r#"
precision mediump float;
void main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }
"#;
    let green_fragment = r#"
precision mediump float;
void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }
"#;
    let mut context = make_context(32, 32);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });

    let red = context
        .create_program_from_essl(vertex, red_fragment)
        .expect("red program");
    let green = context
        .create_program_from_essl(vertex, green_fragment)
        .expect("green program");

    let front_vertices = context.create_buffer();
    let back_vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(front_vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.0, 0.8, -0.8, 0.0, 0.0, 0.8, 0.0],
        BufferUsage::StaticDraw,
    );
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(back_vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, 0.8, -0.8, 0.8, 0.0, 0.8, 0.8],
        BufferUsage::StaticDraw,
    );

    context.use_program(Some(red));
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(front_vertices));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 3, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    context.use_program(Some(green));
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(back_vertices));
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 3, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center");
    assert_eq!(&center[0..4], &[0, 255, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn enabling_depth_test_on_depthless_canvas_records_invalid_operation() {
    let mut context = make_context(8, 8);
    assert_eq!(context.get_error(), WebGlError::NoError);
    context.set_depth_test_enabled(true);
    assert_eq!(context.get_error(), WebGlError::InvalidOperation);

    let mut depth_context = make_context_with_depth(8, 8);
    depth_context.set_depth_test_enabled(true);
    assert_eq!(depth_context.get_error(), WebGlError::NoError);
    depth_context.clear_depth_buffer();
    assert_eq!(depth_context.get_error(), WebGlError::NoError);
}

#[test]
fn clear_depth_buffer_on_depthless_canvas_records_invalid_operation() {
    let mut context = make_context(8, 8);
    context.set_clear_depth(0.5);
    assert_eq!(context.get_error(), WebGlError::NoError);
    context.clear_depth_buffer();
    assert_eq!(context.get_error(), WebGlError::InvalidOperation);
}

#[test]
fn two_samplers_combine_into_one_fragment() {
    let vertex = r#"
attribute vec2 a_position;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_a;
uniform sampler2D u_b;
void main() {
    gl_FragColor = texture2D(u_a, v_uv) + texture2D(u_b, v_uv);
}
"#;
    let mut context = make_context(32, 32);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("two-sampler program links");
    context.use_program(Some(program));

    let a_loc = context
        .get_uniform_location(program, "u_a")
        .expect("u_a sampler location");
    let b_loc = context
        .get_uniform_location(program, "u_b")
        .expect("u_b sampler location");
    context.uniform1i(a_loc, 0);
    context.uniform1i(b_loc, 1);

    let red_texture = context.create_texture();
    context.active_texture(0);
    context.bind_texture_2d(Some(red_texture));
    context.tex_image_2d_rgba8(1, 1, &[255, 0, 0, 255]);

    let green_texture = context.create_texture();
    context.active_texture(1);
    context.bind_texture_2d(Some(green_texture));
    context.tex_image_2d_rgba8(1, 1, &[0, 255, 0, 255]);

    let positions = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(positions));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);

    let uvs = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(uvs));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[0.0, 0.0, 1.0, 0.0, 0.5, 1.0],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(1);
    context.vertex_attrib_pointer_f32(1, 2, false, 0, 0);

    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center");
    assert_eq!(&center[0..4], &[255, 255, 0, 255]);
    let corner = context.read_pixels(0, 0, 1, 1).expect("corner");
    assert_eq!(&corner[0..4], &[0, 0, 255, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn sampler_cube_samples_positive_z_face() {
    let vertex = r#"
attribute vec2 a_position;
varying vec3 v_dir;
void main() {
    v_dir = vec3(0.0, 0.0, 1.0);
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying vec3 v_dir;
uniform samplerCube u_env;
void main() {
    gl_FragColor = textureCube(u_env, v_dir);
}
"#;
    let mut context = make_context(32, 32);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("cube program links");
    context.use_program(Some(program));

    let env_loc = context
        .get_uniform_location(program, "u_env")
        .expect("u_env sampler location");
    context.uniform1i(env_loc, 0);

    let cube = context.create_texture();
    context.active_texture(0);
    context.bind_texture_cube(Some(cube));
    context.tex_image_2d_cube_face(CubeFace::PositiveX, 1, 1, &[255, 0, 0, 255]);
    context.tex_image_2d_cube_face(CubeFace::NegativeX, 1, 1, &[255, 255, 0, 255]);
    context.tex_image_2d_cube_face(CubeFace::PositiveY, 1, 1, &[255, 0, 255, 255]);
    context.tex_image_2d_cube_face(CubeFace::NegativeY, 1, 1, &[0, 255, 255, 255]);
    context.tex_image_2d_cube_face(CubeFace::PositiveZ, 1, 1, &[0, 255, 0, 255]);
    context.tex_image_2d_cube_face(CubeFace::NegativeZ, 1, 1, &[255, 255, 255, 255]);

    let positions = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(positions));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);

    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center");
    assert_eq!(&center[0..4], &[0, 255, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn sampler_cube_binding_2d_texture_records_invalid_operation() {
    let vertex = r#"
attribute vec2 a_position;
varying vec3 v_dir;
void main() {
    v_dir = vec3(0.0, 0.0, 1.0);
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
varying vec3 v_dir;
uniform samplerCube u_env;
void main() {
    gl_FragColor = textureCube(u_env, v_dir);
}
"#;
    let mut context = make_context(8, 8);
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("cube program");
    context.use_program(Some(program));
    let env_loc = context
        .get_uniform_location(program, "u_env")
        .expect("u_env");
    context.uniform1i(env_loc, 0);

    let bad = context.create_texture();
    context.active_texture(0);
    context.bind_texture_2d(Some(bad));
    context.tex_image_2d_rgba8(1, 1, &[0, 0, 0, 255]);
    context.bind_texture_cube(Some(bad));

    let positions = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(positions));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);

    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(context.get_error(), WebGlError::InvalidOperation);
}

#[test]
fn color_mask_alpha_only_clear_preserves_rgb() {
    let mut context = make_context(16, 16);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    });
    context.set_color_mask(false, false, false, true);
    context.clear(wgpu::Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    });
    let px = context.read_pixels(8, 8, 1, 1).expect("read");
    assert_eq!(&px[0..4], &[0, 0, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn color_mask_single_channel_clear_preserves_others() {
    let mut context = make_context(16, 16);
    context.clear(wgpu::Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    context.set_color_mask(false, true, false, false);
    context.clear(wgpu::Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    });
    let px = context.read_pixels(8, 8, 1, 1).expect("read");
    assert_eq!(&px[0..4], &[255, 255, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn color_mask_restores_to_full_clear_after_reset() {
    let mut context = make_context(16, 16);
    context.set_color_mask(false, false, false, true);
    context.clear(wgpu::Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    });
    context.set_color_mask(true, true, true, true);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });
    let px = context.read_pixels(8, 8, 1, 1).expect("read");
    assert_eq!(&px[0..4], &[0, 0, 255, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn color_mask_draw_writes_only_enabled_channels() {
    let mut context = make_context(16, 16);
    context.clear(wgpu::Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    });
    let vertex = r#"
attribute vec2 a_position;
void main() { gl_Position = vec4(a_position, 0.0, 1.0); }
"#;
    let fragment = r#"
precision mediump float;
uniform vec4 u_color;
void main() { gl_FragColor = u_color; }
"#;
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("masked-draw program");
    context.use_program(Some(program));
    let loc = context.get_attrib_location(program, "a_position") as u32;
    let color = context
        .get_uniform_location(program, "u_color")
        .expect("u_color");
    context.uniform4f(color, 1.0, 1.0, 1.0, 1.0);
    context.set_color_mask(true, false, false, true);

    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(loc);
    context.vertex_attrib_pointer_f32(loc, 2, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let px = context.read_pixels(8, 8, 1, 1).expect("read");
    assert_eq!(&px[0..4], &[255, 0, 255, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn uniform_setters_reject_kind_mismatch() {
    let mut context = make_context(8, 8);
    let vertex = r#"
attribute vec2 a_position;
void main() {
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
uniform vec3 u_color;
void main() {
    gl_FragColor = vec4(u_color, 1.0);
}
"#;
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("vec3-uniform program links");
    context.use_program(Some(program));
    let location = context
        .get_uniform_location(program, "u_color")
        .expect("u_color location");

    context.uniform_matrix4fv(
        location,
        &[
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ],
    );
    assert_eq!(context.get_error(), WebGlError::InvalidOperation);

    context.uniform3f(location, 0.5, 0.25, 0.75);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn scalar_after_mat2_uses_emitted_uniform_offset_in_gpu_draw() {
    let mut context = make_context(32, 32);
    let fragment = r#"
precision mediump float;
uniform mat2 u_matrix;
uniform float u_alpha;
void main() {
    gl_FragColor = vec4(u_matrix[0], u_alpha, 1.0);
}
"#;
    let program = context
        .create_program_from_essl(CANONICAL_TRIANGLE_VERTEX_SHADER, fragment)
        .expect("mat2 followed by scalar program links");
    context.use_program(Some(program));
    let alpha = context
        .get_uniform_location(program, "u_alpha")
        .expect("u_alpha location");
    context.uniform1f(alpha, 0.625);

    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    context.enable_vertex_attrib_array(0);
    context.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center read");
    assert_eq!(&center[0..4], &[0, 0, 159, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}

#[test]
fn matrix3_uniform_transform_draws_with_reflected_column_stride() {
    let mut context = make_context(32, 32);
    let vertex = r#"
attribute vec2 a_position;
uniform mat3 u_transform;
void main() {
    vec3 transformed = u_transform * vec3(a_position, 1.0);
    gl_Position = vec4(transformed.xy, 0.0, 1.0);
}
"#;
    let fragment = r#"
precision mediump float;
void main() {
    gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
"#;
    let program = context
        .create_program_from_essl(vertex, fragment)
        .expect("mat3 transform program links");
    context.use_program(Some(program));
    let transform = context
        .get_uniform_location(program, "u_transform")
        .expect("u_transform location");
    context.uniform_matrix3fv(
        transform,
        &[
            1.0, 0.0, 0.0,
            0.0, 1.0, 0.0,
            0.0, 0.0, 1.0,
        ],
    );

    let vertices = context.create_buffer();
    context.bind_buffer(BufferTarget::ArrayBuffer, Some(vertices));
    context.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-0.8, -0.8, 0.8, -0.8, 0.0, 0.8],
        BufferUsage::StaticDraw,
    );
    let position = context.get_attrib_location(program, "a_position") as u32;
    context.enable_vertex_attrib_array(position);
    context.vertex_attrib_pointer_f32(position, 2, false, 0, 0);
    context.draw_arrays(PrimitiveMode::Triangles, 0, 3);

    let center = context.read_pixels(16, 16, 1, 1).expect("center read");
    assert_eq!(&center[0..4], &[0, 255, 0, 255]);
    assert_eq!(context.get_error(), WebGlError::NoError);
}
