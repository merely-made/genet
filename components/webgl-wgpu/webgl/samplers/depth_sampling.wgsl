// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

@group(0) @binding(0) var source: texture_depth_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let position = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(position[index], 0.0, 1.0);
}

@fragment
fn scalar_main(@builtin(position) position: vec4<f32>) -> @location(0) f32 {
    return textureLoad(source, vec2<i32>(position.xy), 0);
}

@fragment
fn depth_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    return textureLoad(source, vec2<i32>(position.xy), 0);
}
