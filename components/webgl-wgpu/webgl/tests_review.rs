// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0
use super::test_support::{make_context, make_device_with_features};
use super::*;
use webgl_api::{BufferData, ClearBufferValue, Command, Reply, UniformList};

fn triangle(gl: &mut WebGlContext) {
    let buffer = gl.create_buffer();
    gl.bind_buffer(BufferTarget::ArrayBuffer, Some(buffer));
    gl.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1., -1., 3., -1., -1., 3.],
        BufferUsage::StaticDraw,
    );
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
}

#[test]
fn validation_errors_and_shared_device_budget_are_recoverable() {
    let (device, queue) = make_device_with_features(wgpu::Features::empty());
    let device = crate::WebGlDevice::from(device);
    let budget = device.clone();
    let create = || {
        WebGlContext::from_canvas(
            WebGlCanvas::with_depth_stencil(
                device.clone(),
                queue.clone(),
                WebGlCanvasDescriptor::new(1, 1),
                false,
            )
            .unwrap(),
        )
    };
    let mut a = create();
    let mut b = create();
    let initial = budget.live_bytes();
    budget.set_limit(initial + 12);
    let buffer = a.create_buffer();
    a.bind_buffer(BufferTarget::ArrayBuffer, Some(buffer));
    let store = || Command::BufferData {
        target: 0x8892,
        data: BufferData::Size(8),
        usage: 0x88e4,
    };
    a.dispatch(store());
    assert_eq!(a.get_error(), WebGlError::NoError);
    assert_eq!(budget.live_bytes(), initial + 8);
    let texture = b.create_texture();
    b.bind_texture_2d(Some(texture));
    b.tex_image_2d_rgba8(2, 1, &[1; 8]);
    assert_eq!(b.get_error(), WebGlError::OutOfMemory);
    assert!(!b.textures.contains_key(&texture));
    a.dispatch(Command::Delete {
        kind: ObjectKind::Buffer,
        object: ObjectId(buffer.0),
    });
    assert_eq!(budget.live_bytes(), initial);
    b.tex_image_2d_rgba8(2, 1, &[1; 8]);
    assert_eq!(b.get_error(), WebGlError::NoError);
    // Invalid native usage exercises a real device validation error, not a
    // fake GL enum or an over-limit size.
    assert_eq!(
        allocation::buffer(&device, "invalid buffer", 4, wgpu::BufferUsages::empty()).unwrap_err(),
        WebGlError::InvalidOperation
    );
    assert_eq!(budget.live_bytes(), initial + 8);
    drop((a, b));
    assert_eq!(budget.live_bytes(), 0);
}

#[test]
fn webgl1_buffer_target_is_fixed_by_first_bind_even_before_storage() {
    for (first, second) in [
        (BufferTarget::ArrayBuffer, BufferTarget::ElementArrayBuffer),
        (BufferTarget::ElementArrayBuffer, BufferTarget::ArrayBuffer),
    ] {
        let mut gl = make_context(1, 1);
        let buffer = gl.create_buffer();
        gl.bind_buffer(first, Some(buffer));
        gl.bind_buffer(first, None);
        gl.bind_buffer(second, Some(buffer));
        assert_eq!(gl.get_error(), WebGlError::InvalidOperation);
        assert_eq!(gl.bound_buffer_for_target(second), None);
        gl.bind_buffer(first, Some(buffer));
        assert_eq!(gl.get_error(), WebGlError::NoError);
    }
}

#[test]
fn discard_validates_clears_without_touching_pixels_and_reuses_clear_pipeline() {
    let mut gl = make_context(2, 2);
    gl.profile = Profile::WebGl2;
    gl.clear(wgpu::Color::BLUE);
    gl.dispatch(Command::Enable(0x8c89));
    gl.dispatch(Command::ClearColor([1., 0., 0., 1.]));
    gl.dispatch(Command::Clear(0x4000));
    gl.clear_typed_buffer(
        0x1800,
        0,
        ClearBufferValue::Float(UniformList {
            values: vec![1.; 4],
            src_offset: 0,
            src_length: 0,
        }),
    )
    .unwrap();
    assert_eq!(gl.read_pixels(0, 0, 1, 1).unwrap(), [0, 0, 255, 255]);
    assert_eq!(gl.get_error(), WebGlError::NoError);
    gl.dispatch(Command::Clear(1));
    assert_eq!(gl.get_error(), WebGlError::InvalidValue);
    gl.dispatch(Command::Disable(0x8c89));
    gl.dispatch(Command::Enable(0x0c11));
    gl.scissor(0, 0, 2, 2);
    gl.dispatch(Command::Clear(0x4000));
    let first = gl.clears.color.values().next().unwrap().clone();
    gl.dispatch(Command::ClearColor([0., 1., 0., 1.]));
    gl.dispatch(Command::Clear(0x4000));
    assert_eq!(gl.clears.color.values().next(), Some(&first));
    assert_eq!(gl.read_pixels(0, 0, 1, 1).unwrap(), [0, 255, 0, 255]);
}

#[test]
fn repeated_lookup_is_bounded_and_batched_draws_observe_uniform_order() {
    let mut gl = make_context(4, 2);
    let program=gl.create_program_from_essl("attribute vec2 p; void main(){gl_Position=vec4(p,0.,1.);}",
        "precision mediump float; uniform float gain; void main(){gl_FragColor=vec4(gain,0.,0.,1.);}").unwrap();
    gl.use_program(Some(program));
    let lookup = |gl: &mut WebGlContext| {
        let Reply::Object(id) = gl.dispatch(Command::GetUniformLocation {
            program: ObjectId(program.0),
            name: "gain".into(),
        }) else {
            panic!("location")
        };
        id
    };
    triangle(&mut gl);
    let id = lookup(&mut gl);
    let names = gl.objects.len();
    for _ in 0..512 {
        assert_eq!(lookup(&mut gl), id);
    }
    assert_eq!(gl.objects.len(), names);
    let gain = gl.live_uniform(id).unwrap();
    gl.dispatch(Command::Enable(0x0c11));
    for i in 0..4 {
        gl.scissor(i, 0, 1, 2);
        gl.uniform1f(gain, (i % 2) as f32);
        gl.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    }
    assert!(gl.canvas.queue.pending() >= 4);
    assert_eq!(
        gl.read_pixels(0, 0, 4, 1).unwrap(),
        [0, 0, 0, 255, 255, 0, 0, 255].repeat(2)
    );
    assert_eq!(gl.canvas.queue.pending(), 0);
    assert_eq!(gl.get_error(), WebGlError::NoError);
    gl.link_program(program);
    assert!(!gl.objects.contains_key(&id));
    assert_eq!(gl.live_uniform(id), Err(WebGlError::InvalidOperation));
    assert_ne!(lookup(&mut gl), id);
    assert_eq!(gl.objects.len(), names);
}

#[test]
fn sampler_array_aliases_partial_updates_and_atomic_errors() {
    let mut gl = make_context(4, 4);
    gl.profile = Profile::WebGl2;
    let program = gl.create_program_from_essl(
        "#version 300 es\nvoid main(){gl_Position=vec4(0.);}",
        "#version 300 es\nprecision highp float;
         uniform sampler2D maps[3]; uniform sampler2D tail; out vec4 color;
         void main(){color=texture(maps[1],vec2(0.))+texture(tail,vec2(0.));}",
    ).unwrap();
    gl.use_program(Some(program));
    let mut location = |name: &str| {
        let reply = gl.dispatch(Command::GetUniformLocation {
            program: ObjectId(program.0), name: name.into(),
        });
        let Reply::Object(id) = reply else { panic!("{name}") };
        id
    };
    let (base, first, second, tail) = (location("maps"), location("maps[0]"), location("maps[1]"), location("tail"));
    let set = |gl: &mut WebGlContext, location, values| {
        gl.dispatch(Command::Uniform1iv {
            location, data: UniformList { values, src_offset: 0, src_length: 0 },
        });
        gl.get_error()
    };
    let unit = |gl: &WebGlContext, id| {
        let webgl_api::UniformValue::Int(values) = gl.get_uniform(program, id).unwrap() else { panic!() };
        values[0]
    };
    assert_eq!(set(&mut gl, base, vec![2, 3]), WebGlError::NoError);
    assert_eq!((unit(&gl, first), unit(&gl, second)), (2, 3));
    assert_eq!(set(&mut gl, first, vec![4, -1]), WebGlError::InvalidValue);
    assert_eq!(unit(&gl, base), 2);
    assert_eq!(set(&mut gl, second, vec![4, 5, 6]), WebGlError::NoError);
    assert_eq!((unit(&gl, second), unit(&gl, tail)), (4, 0));
}

#[test]
fn nested_matrix_columns_render_and_array_handles_expire() {
    let mut gl = make_context(4, 4);
    gl.profile = Profile::WebGl2;
    let program = gl.create_program_from_essl(
        "#version 300 es\nin vec2 p; void main(){gl_Position=vec4(p,0.,1.);}",
        "#version 300 es\nprecision highp float;
         struct S { mat3x2 m; float tail; };
         uniform S u; uniform float gain[2]; uniform float unused;
         out vec4 color;
         void main(){color=vec4(u.m[0].x,u.m[2].y,u.tail,gain[1]);}",
    ).unwrap();
    gl.use_program(Some(program));
    triangle(&mut gl);
    let location = |gl: &mut WebGlContext, name: &str| {
        gl.dispatch(Command::GetUniformLocation { program: ObjectId(program.0), name: name.into() })
    };
    for name in ["unused", "gain[2]", "gain[+1]", "u.tail[0]"] {
        assert!(matches!(location(&mut gl, name), Reply::Null), "{name}");
    }
    let Reply::Object(matrix) = location(&mut gl, "u.m") else { panic!("matrix") };
    let Reply::Object(tail) = location(&mut gl, "u.tail") else { panic!("tail") };
    let Reply::Object(alpha) = location(&mut gl, "gain[1]") else { panic!("array") };
    gl.dispatch(Command::UniformMatrix3x2fv {
        location: matrix,
        transpose: false,
        data: UniformList { values: vec![1., 0., 0., 0., 0., 0.25], src_offset: 0, src_length: 0 },
    });
    gl.uniform1f(gl.live_uniform(tail).unwrap(), 0.5);
    gl.uniform1f(gl.live_uniform(alpha).unwrap(), 1.);
    gl.draw_arrays(PrimitiveMode::Triangles, 0, 3);
    assert_eq!(gl.get_error(), WebGlError::NoError);
    assert_eq!(gl.read_pixels(1, 1, 1, 1).unwrap(), [255, 64, 128, 255]);
    gl.link_program(program);
    for handle in [matrix, tail, alpha] {
        assert!(matches!(gl.get_uniform(program, handle), Err(WebGlError::InvalidOperation)));
    }
    let Reply::Object(live) = location(&mut gl, "gain[1]") else { panic!("relinked") };
    gl.use_program(None);
    gl.dispatch(Command::Delete { kind: ObjectKind::Program, object: ObjectId(program.0) });
    assert_eq!(gl.live_uniform(live), Err(WebGlError::InvalidOperation));
}

#[test]
fn both_stages_reach_sixteen_units_and_share_one_integer_table() {
    let mut gl = make_context(2, 2);
    gl.profile = Profile::WebGl2;
    let limits = gl.shader_limits().textures;
    assert_eq!(
        (limits.vertex, limits.fragment, limits.combined),
        (16, 16, 32)
    );
    triangle(&mut gl);
    gl.active_texture(31);
    let texture = gl.create_texture();
    gl.bind_texture_2d(Some(texture));
    gl.tex_image_2d_rgba8(1, 1, &[255, 0, 0, 255]);
    gl.active_texture(32);
    assert_eq!(gl.get_error(), WebGlError::InvalidEnum);
    let stage = |prefix: &str, n: usize, integer: bool| {
        let ty = if integer {
            "highp usampler2D"
        } else {
            "sampler2D"
        };
        let mut decls = String::from("#version 300 es\nprecision highp float;\n");
        let mut sum = String::from("vec4(0.)");
        for i in 0..n {
            decls.push_str(&format!("uniform {ty} {prefix}{i};\n"));
            sum.push_str(&format!("+vec4(texture({prefix}{i},vec2(0.5)))"));
        }
        if prefix == "v" {
            format!(
                "{decls}layout(location=0) in vec2 p; out vec4 a; void main(){{gl_Position=vec4(p,0.,1.);a={sum};}}"
            )
        } else {
            format!("{decls}in vec4 a;out vec4 color;void main(){{color=a+{sum};}}")
        }
    };
    for integer in [false, true] {
        let vertex = stage("v", 16, integer);
        let fragment = stage("f", 16, integer);
        let program = gl.create_program_from_essl(&vertex, &fragment).unwrap();
        gl.use_program(Some(program));
        if !integer {
            let loc = gl.get_uniform_location(program, "f15").unwrap();
            gl.uniform1i(loc, 31);
        }
        gl.draw_arrays(PrimitiveMode::Triangles, 0, 3);
        assert_eq!(gl.get_error(), WebGlError::NoError);
        let expected = if integer { 0 } else { 255 };
        assert_eq!(gl.read_pixels(0, 0, 1, 1).unwrap(), [expected, 0, 0, 255]);
        assert_eq!(gl.get_error(), WebGlError::NoError);
        assert!(
            gl.create_program_from_essl(&stage("v", 17, integer), &fragment)
                .is_none()
        );
        assert_eq!(gl.get_error(), WebGlError::InvalidOperation);
    }
}
