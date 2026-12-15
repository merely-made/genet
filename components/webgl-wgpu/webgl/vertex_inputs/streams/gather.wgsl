// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

struct Params {
    // first vertex, vertices per instance (0 for raster), initial vertex and instance
    draw: vec4u,
    // record count, stride in words, field offset, field width
    output: vec4u,
    // byte offset relative to the bound window, byte stride, divisor, scalar bytes
    source: vec4u,
    // GL type (0 for generic), size, integer input, normalized
    format: vec4u,
    generic: vec4u,
    // first element, exclusive end, destination offset, copies << 1 | header
    window: vec4u,
}

@group(0) @binding(0) var<storage, read> data: array<u32>;
@group(0) @binding(1) var<storage, read_write> records: array<u32>;
@group(0) @binding(2) var<uniform> p: Params;

fn component(start: u32, lane: u32) -> u32 {
    let ty = p.format.x;
    if ty == 0u { return p.generic[lane]; }
    let integer = p.format.z != 0u;
    if lane >= p.format.y {
        return select(0u, select(bitcast<u32>(1.0f), 1u, integer), lane == 3u);
    }
    let packed = ty == 0x8d9fu || ty == 0x8368u;
    let address = start + select(lane * p.source.w, 0u, packed);
    let word = data[address / 4u];
    if ty == 0x1406u { return word; }
    if ty == 0x140bu { return bitcast<u32>(unpack2x16float(word)[(address >> 1u) & 1u]); }
    let bits = select(p.source.w * 8u, select(10u, 2u, lane == 3u), packed);
    let shift = select((address & 3u) * 8u, lane * 10u, packed);
    let mask = 0xffffffffu >> (32u - bits);
    let raw = (word >> shift) & mask;
    let signed = ty == 0x8d9fu || (!packed && (ty & 1u) == 0u);
    let extend = 32u - bits;
    let value = bitcast<i32>(raw << extend) >> extend;
    if integer { return select(raw, bitcast<u32>(value), signed); }
    var f = select(f32(raw), f32(value), signed);
    if p.format.w != 0u {
        f = max(-1.0, f / f32(select(mask, mask >> 1u, signed)));
    }
    return bitcast<u32>(f);
}

@compute @workgroup_size(64)
fn gather(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= p.output.x { return; }
    let i = p.draw.z + id.x;
    var vertex = i;
    var instance = i;
    if p.draw.y != 0u {
        vertex = p.draw.x + i % p.draw.y;
        instance = p.draw.w + i / p.draw.y;
    }
    var element = vertex;
    if p.source.z != 0u { element = instance / p.source.z; }
    if element < p.window.x || element >= p.window.y { return; }
    let start = p.source.x + (element - p.window.x) * p.source.y;
    let dest = p.window.z + id.x * p.output.y;
    let copies = p.window.w >> 1u;
    if (p.window.w & 1u) != 0u {
        records[dest] = vertex;
        records[dest+1u] = instance;
    }
    for (var lane = 0u; lane < p.output.w; lane++) {
        let value = component(start, lane);
        for (var copy = 0u; copy < copies; copy++) {
            records[dest + copy * (p.output.y / copies) + p.output.z + lane] = value;
        }
    }
}
