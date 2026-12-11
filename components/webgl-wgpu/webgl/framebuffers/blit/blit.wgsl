// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

struct Blit {
    origin: vec2<f32>,
    source_center: vec2<f32>,
    step: vec2<f32>,
    size: vec2<i32>,
    layer: i32,
    flags: u32,
    stencil_bit: u32,
}

@group(0) @binding(0) var source: SOURCE_TYPE;
@group(0) @binding(1) var<uniform> blit: Blit;

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let points = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(points[index], 0.0, 1.0);
}

fn source_position(position: vec4<f32>) -> vec2<f32> {
    return fma(blit.step, position.xy - blit.origin - vec2(0.5), blit.source_center);
}

fn texel(p: vec2<i32>) -> TEXEL_TYPE {
    let xy = clamp(p, vec2(0), blit.size - vec2(1));
    return textureLoad(source, LOAD_COORD, 0);
}
