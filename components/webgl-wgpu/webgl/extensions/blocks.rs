// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{BlockFormat, Tf};

pub(super) const S3TC: &[BlockFormat] = &[
    BlockFormat {
        name: "COMPRESSED_RGB_S3TC_DXT1_EXT",
        gl: 0x83f0,
        native: Tf::Bc1RgbaUnorm,
    },
    BlockFormat {
        name: "COMPRESSED_RGBA_S3TC_DXT1_EXT",
        gl: 0x83f1,
        native: Tf::Bc1RgbaUnorm,
    },
    BlockFormat {
        name: "COMPRESSED_RGBA_S3TC_DXT3_EXT",
        gl: 0x83f2,
        native: Tf::Bc2RgbaUnorm,
    },
    BlockFormat {
        name: "COMPRESSED_RGBA_S3TC_DXT5_EXT",
        gl: 0x83f3,
        native: Tf::Bc3RgbaUnorm,
    },
];
pub(super) const S3TC_SRGB: &[BlockFormat] = &[
    BlockFormat {
        name: "COMPRESSED_SRGB_S3TC_DXT1_EXT",
        gl: 0x8c4c,
        native: Tf::Bc1RgbaUnormSrgb,
    },
    BlockFormat {
        name: "COMPRESSED_SRGB_ALPHA_S3TC_DXT1_EXT",
        gl: 0x8c4d,
        native: Tf::Bc1RgbaUnormSrgb,
    },
    BlockFormat {
        name: "COMPRESSED_SRGB_ALPHA_S3TC_DXT3_EXT",
        gl: 0x8c4e,
        native: Tf::Bc2RgbaUnormSrgb,
    },
    BlockFormat {
        name: "COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT",
        gl: 0x8c4f,
        native: Tf::Bc3RgbaUnormSrgb,
    },
];
pub(super) const RGTC: &[BlockFormat] = &[
    BlockFormat {
        name: "COMPRESSED_RED_RGTC1_EXT",
        gl: 0x8dbb,
        native: Tf::Bc4RUnorm,
    },
    BlockFormat {
        name: "COMPRESSED_SIGNED_RED_RGTC1_EXT",
        gl: 0x8dbc,
        native: Tf::Bc4RSnorm,
    },
    BlockFormat {
        name: "COMPRESSED_RED_GREEN_RGTC2_EXT",
        gl: 0x8dbd,
        native: Tf::Bc5RgUnorm,
    },
    BlockFormat {
        name: "COMPRESSED_SIGNED_RED_GREEN_RGTC2_EXT",
        gl: 0x8dbe,
        native: Tf::Bc5RgSnorm,
    },
];

pub(super) const BPTC: &[BlockFormat] = &[
    BlockFormat {
        name: "COMPRESSED_RGBA_BPTC_UNORM_EXT",
        gl: 0x8e8c,
        native: Tf::Bc7RgbaUnorm,
    },
    BlockFormat {
        name: "COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT",
        gl: 0x8e8d,
        native: Tf::Bc7RgbaUnormSrgb,
    },
    BlockFormat {
        name: "COMPRESSED_RGB_BPTC_SIGNED_FLOAT_EXT",
        gl: 0x8e8e,
        native: Tf::Bc6hRgbFloat,
    },
    BlockFormat {
        name: "COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT_EXT",
        gl: 0x8e8f,
        native: Tf::Bc6hRgbUfloat,
    },
];
