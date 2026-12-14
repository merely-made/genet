// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::compile_linked;
use webgl_essl::reflect::UniformStorage;

#[test]
fn nested_two_row_matrices_survive_the_vulkan_writer() {
    let fragment = "#version 300 es
precision highp float;
struct Leaf { mat2 smallMatrix; mat3x2 wide; float after; };
struct Outer { vec2 before; Leaf leaf; mat4x2 other; };
uniform Outer u;
uniform mat3x2 padded[2];
out vec4 color;
void main() {
    color = vec4(u.leaf.smallMatrix[1] + u.leaf.wide[2] + padded[1][2],
                 u.other[3].x + u.before.y, u.leaf.after);
}";
    let linked = compile_linked(
        "#version 300 es\nvoid main(){gl_Position=vec4(1.);}",
        fragment,
    )
    .expect("uniform structures link");
    let module = naga::front::wgsl::parse_str(&linked.fragment_wgsl).unwrap();
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap();
    naga::back::spv::write_vec(&module, &info, &Default::default(), None)
        .expect("the physical uniform layout is writable as SPIR-V");
    for (name, offset, stride) in [
        ("u.leaf.smallMatrix", 16, Some(8)),
        ("u.leaf.wide", 32, Some(8)),
        ("u.leaf.after", 56, None),
        ("u.other", 64, Some(8)),
        ("padded[0]", 96, Some(8)),
    ] {
        let uniform = linked
            .reflection
            .active_uniforms
            .iter()
            .find(|v| v.name == name)
            .unwrap();
        let UniformStorage::Block {
            byte_offset,
            matrix_stride,
            ..
        } = uniform.storage
        else {
            panic!("{name}")
        };
        assert_eq!((byte_offset, matrix_stride), (offset, stride), "{name}");
    }
}
