// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::webgl::test_support::make_context;
use webgl_api::{BufferData, Command};

#[test]
fn repeated_draw_reuses_group_until_texture_or_sampler_changes() {
    let mut gl = make_context(4, 4);
    let program = gl
        .create_program_from_essl(
            "attribute vec2 p; void main() { gl_Position=vec4(p,0.,1.); }",
            "precision mediump float; uniform sampler2D image; uniform float gain;
         void main() { gl_FragColor=texture2D(image,vec2(0.5))*gain; }",
        )
        .unwrap();
    gl.use_program(Some(program));
    let gain = gl.get_uniform_location(program, "gain").unwrap();
    gl.uniform1f(gain, 1.);
    let positions = gl.create_buffer();
    gl.bind_buffer(BufferTarget::ArrayBuffer, Some(positions));
    gl.buffer_data_f32(
        BufferTarget::ArrayBuffer,
        &[-1., -1., 3., -1., -1., 3.],
        BufferUsage::StaticDraw,
    );
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 2, false, 0, 0);
    let id = gl.create_texture();
    gl.bind_texture_2d(Some(id));
    gl.tex_image_2d_rgba8(2, 2, &[0, 0, 255, 255].repeat(4));
    gl.dispatch(Command::GenerateMipmap(0x0de1));
    let draw = |gl: &mut WebGlContext, rgba: [u8; 4]| {
        gl.draw_arrays(PrimitiveMode::Triangles, 0, 3);
        assert_eq!(gl.get_error(), WebGlError::NoError);
        assert_eq!(&gl.read_pixels(1, 1, 1, 1).unwrap()[..4], &rgba);
        let bindings = &gl.programs[&program].bindings;
        let SamplerCompanion::Native(sampler) = &bindings.companions[0] else {
            panic!()
        };
        (
            bindings.uniform.as_ref().unwrap().buffer.clone(),
            bindings.samplers[0].view.clone(),
            sampler.clone(),
            bindings.groups[0].as_ref().unwrap().1.clone(),
        )
    };
    let initial = draw(&mut gl, [0, 0, 255, 255]);
    assert_eq!(initial, draw(&mut gl, [0, 0, 255, 255]));
    gl.uniform1f(gain, 0.);
    assert_eq!(initial, draw(&mut gl, [0; 4]));
    gl.uniform1f(gain, 1.);
    let fbo = gl.create_framebuffer();
    gl.bind_framebuffer(Some(fbo));
    gl.framebuffer_texture_2d(Some(id));
    gl.clear(wgpu::Color::GREEN);
    gl.bind_framebuffer(None);
    let refreshed = draw(&mut gl, [0, 255, 0, 255]);
    assert_eq!(refreshed.0, initial.0);
    assert_ne!(refreshed.1, initial.1);
    assert_eq!(refreshed.2, initial.2);
    assert_ne!(refreshed.3, initial.3);
    gl.tex_image_2d_rgba8(2, 2, &[255, 0, 0, 255].repeat(4));
    let uploaded = draw(&mut gl, [255, 0, 0, 255]);
    assert_ne!(uploaded.1, refreshed.1);
    assert_eq!(uploaded.2, refreshed.2);
    gl.dispatch(Command::SetTexParameter {
        target: 0x0de1,
        pname: 0x2800,
        value: 0x2600 as f64,
    });
    let changed = draw(&mut gl, [255, 0, 0, 255]);
    assert_eq!(uploaded.1, changed.1);
    assert_ne!(uploaded.2, changed.2);
    assert_ne!(uploaded.3, changed.3);
}

#[test]
fn client_patches_and_copies_preserve_mirror_and_failed_replacement_keeps_store() {
    let mut gl = make_context(1, 1);
    gl.profile = Profile::WebGl2;
    let id = gl.create_buffer();
    gl.bind_buffer(BufferTarget::ArrayBuffer, Some(id));
    let store = |size| Command::BufferData {
        target: 0x8892,
        data: BufferData::Size(size),
        usage: 0x88e4,
    };
    gl.dispatch(store(9));
    let buffer = gl.buffers.get_mut(&id).unwrap();
    buffer.write_bytes(&gl.canvas, 1, &[1, 2, 3, 4]).unwrap();
    buffer.write_bytes(&gl.canvas, 4, &[5, 6, 7, 8]).unwrap();
    buffer.write_bytes(&gl.canvas, 8, &[9]).unwrap();
    let expected = [0, 1, 2, 3, 5, 6, 7, 8, 9];
    for _ in 0..3 {
        let data = buffer.cpu_bytes(&gl.canvas, 0..9).unwrap().unwrap();
        assert!(matches!(data, std::borrow::Cow::Borrowed(_)));
        assert_eq!(data.as_ref(), &expected);
    }
    gl.dispatch(store(-1));
    assert_eq!(gl.get_error(), WebGlError::InvalidValue);
    gl.dispatch(store(gl.canvas.device.limits().max_buffer_size as i64 + 1));
    assert_eq!(gl.get_error(), WebGlError::OutOfMemory);
    assert_eq!(gl.get_error(), WebGlError::NoError);
    let copy = gl.create_buffer();
    gl.bind_buffer(BufferTarget::CopyWriteBuffer, Some(copy));
    gl.buffer_data_raw(0x8f37, BufferData::Size(8), 0x88e4)
        .unwrap();
    gl.copy_buffer_sub_data(0x8892, 0x8f37, 0, 0, 8).unwrap();
    assert_eq!(gl.buffers[&copy].bytes.as_deref(), Some(&expected[..8]));
    let buffer = gl.buffers.get_mut(&id).unwrap();
    buffer.mark_gpu_modified();
    buffer.write_bytes(&gl.canvas, 2, &[12, 13, 14]).unwrap();
    assert_eq!(
        buffer
            .cpu_bytes(&gl.canvas, 0..9)
            .unwrap()
            .unwrap()
            .as_ref(),
        &[0, 1, 12, 13, 14, 6, 7, 8, 9]
    );
    buffer.write_bytes(&gl.canvas, 0, &[0; 4]).unwrap();
    assert!(buffer.gpu_written);
    buffer.write_bytes(&gl.canvas, 0, &expected).unwrap();
    assert!(!buffer.gpu_written);
    buffer.mark_gpu_modified();
    assert_eq!(
        buffer
            .cpu_bytes(&gl.canvas, 0..9)
            .unwrap()
            .unwrap()
            .as_ref(),
        &expected
    );
}
