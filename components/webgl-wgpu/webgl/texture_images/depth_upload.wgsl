// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

struct Upload {
    origin: vec2<u32>,
    stencil_bit: u32,
    padding: u32,
}

@group(0) @binding(0) var pixels: texture_2d<u32>;
@group(0) @binding(1) var<uniform> upload: Upload;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let position = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(position[index], 0.0, 1.0);
}

fn texel(position: vec4<f32>) -> vec4<u32> {
    return textureLoad(pixels, vec2<i32>(position.xy) - vec2<i32>(upload.origin), 0);
}

@fragment
fn depth_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    return bitcast<f32>(texel(position).r);
}

@fragment
fn stencil_main(@builtin(position) position: vec4<f32>) {
    if upload.stencil_bit != 0u && (texel(position).g & upload.stencil_bit) == 0u {
        discard;
    }
}
