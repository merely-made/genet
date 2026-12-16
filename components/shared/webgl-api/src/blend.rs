// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

#[derive(Debug, PartialEq)]
pub enum BlendCommand {
    Color([f32; 4]),
    Equation {
        rgb: u32,
        alpha: u32,
    },
    Factors {
        src_rgb: u32,
        dst_rgb: u32,
        src_alpha: u32,
        dst_alpha: u32,
    },
}
