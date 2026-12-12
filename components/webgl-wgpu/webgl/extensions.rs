// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeSet;

use super::formats::{FloatPrecision, HALF_FLOAT_OES};
use super::*;
use webgl_api::Reply;
use wgpu::Features as F;
use wgpu::TextureFormat as Tf;

pub(super) const FBO_RENDER_MIPMAP: &str = "OES_fbo_render_mipmap";
pub(super) const INDEX_UINT: &str = "OES_element_index_uint";
pub(super) const ANGLE_INSTANCING: &str = "ANGLE_instanced_arrays";
pub(super) const OES_VERTEX_ARRAY: &str = "OES_vertex_array_object";
pub(super) const BLEND_MINMAX: &str = "EXT_blend_minmax";
pub(super) const FRAG_DEPTH: &str = "EXT_frag_depth";
pub(super) const STANDARD_DERIVATIVES: &str = "OES_standard_derivatives";
pub(super) const DEPTH_TEXTURE: &str = "WEBGL_depth_texture";
pub(super) const FLOAT_TEXTURE: &str = "OES_texture_float";
pub(super) const HALF_FLOAT_TEXTURE: &str = "OES_texture_half_float";
const FLOAT_TEXTURE_LINEAR: &str = "OES_texture_float_linear";
const HALF_FLOAT_TEXTURE_LINEAR: &str = "OES_texture_half_float_linear";
const DEBUG_RENDERER: &str = "WEBGL_debug_renderer_info";

#[derive(Clone, Copy)]
enum ProfileRange {
    Both,
    One,
    Two,
}
use ProfileRange::{Both, One, Two};

#[derive(Clone, Copy)]
enum Requires {
    Core,
    Features(F),
    Downlevel(wgpu::DownlevelFlags),
    DrawBuffers,
    Multiview,
    NoNativePath,
}
use Requires::{Core, Downlevel, DrawBuffers, Features, Multiview, NoNativePath};

#[derive(Clone, Copy)]
pub(super) struct BlockFormat {
    pub name: &'static str,
    pub gl: u32,
    pub native: Tf,
}

const S3TC: &[BlockFormat] = &[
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
const S3TC_SRGB: &[BlockFormat] = &[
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
const RGTC: &[BlockFormat] = &[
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

#[derive(Clone, Copy)]
enum Semantics {
    Missing,
    IndexUint,
    DebugRenderer,
    DepthTexture,
    FloatTexture(FloatPrecision),
    FloatTextureLinear(FloatPrecision),
    Constants(&'static [(&'static str, u32)]),
    Compressed(&'static [BlockFormat]),
}

struct Entry {
    name: &'static str,
    profile: ProfileRange,
    requires: Requires,
    semantics: Semantics,
}

impl Entry {
    const fn webgl1_core(name: &'static str, constants: &'static [(&'static str, u32)]) -> Self {
        Self { name, profile: One, requires: Core, semantics: Semantics::Constants(constants) }
    }

    const fn missing(name: &'static str, profile: ProfileRange, requires: Requires) -> Self {
        Self {
            name,
            profile,
            requires,
            semantics: Semantics::Missing,
        }
    }

    const fn bc(name: &'static str, formats: &'static [BlockFormat]) -> Self {
        Self {
            name,
            profile: Both,
            requires: Features(F::TEXTURE_COMPRESSION_BC),
            semantics: Semantics::Compressed(formats),
        }
    }
}

// The pinned extension pages include promoted WebGL 1 names. A backend
// feature is only a prerequisite: entries without complete Genet semantics
// stay in this catalog without becoming capabilities.
const CATALOG: &[Entry] = &[
    Entry::webgl1_core(ANGLE_INSTANCING, &[("VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE", 0x88fe)]),
    Entry::webgl1_core(BLEND_MINMAX, &[("MIN_EXT", 0x8007), ("MAX_EXT", 0x8008)]),
    Entry::missing("EXT_clip_control", Both, Core),
    Entry::missing(
        "EXT_color_buffer_float",
        Two,
        Features(F::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES),
    ),
    Entry::missing("EXT_color_buffer_half_float", Both, Core),
    Entry::missing(
        "EXT_conservative_depth",
        Two,
        Features(F::SHADER_EARLY_DEPTH_TEST),
    ),
    Entry::missing("EXT_depth_clamp", Both, Features(F::DEPTH_CLIP_CONTROL)),
    Entry::missing(
        "EXT_disjoint_timer_query",
        One,
        Features(F::TIMESTAMP_QUERY),
    ),
    Entry::missing(
        "EXT_disjoint_timer_query_webgl2",
        Two,
        Features(F::TIMESTAMP_QUERY),
    ),
    Entry::missing("EXT_float_blend", Both, Features(F::FLOAT32_BLENDABLE)),
    // WGSL fragment depth is native on the same device as WebGL 2 core.
    Entry::webgl1_core(FRAG_DEPTH, &[]),
    Entry::missing(
        "EXT_polygon_offset_clamp",
        Both,
        Downlevel(wgpu::DownlevelFlags::DEPTH_BIAS_CLAMP),
    ),
    Entry::missing(
        "EXT_render_snorm",
        Two,
        Features(F::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES),
    ),
    Entry::missing("EXT_shader_texture_lod", One, Core),
    Entry::missing("EXT_sRGB", One, Core),
    Entry::missing(
        "EXT_texture_compression_bptc",
        Both,
        Features(F::TEXTURE_COMPRESSION_BC),
    ),
    Entry::bc("EXT_texture_compression_rgtc", RGTC),
    Entry::missing(
        "EXT_texture_filter_anisotropic",
        Both,
        Downlevel(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING),
    ),
    Entry::missing("EXT_texture_mirror_clamp_to_edge", Both, NoNativePath),
    Entry::missing(
        "EXT_texture_norm16",
        Two,
        Features(F::TEXTURE_FORMAT_16BIT_NORM),
    ),
    Entry::missing("KHR_parallel_shader_compile", Both, Core),
    Entry::missing("NV_shader_noperspective_interpolation", Two, Core),
    Entry::missing("OES_draw_buffers_indexed", Two, DrawBuffers),
    Entry {
        name: INDEX_UINT,
        profile: One,
        requires: Core,
        semantics: Semantics::IndexUint,
    },
    Entry::webgl1_core(FBO_RENDER_MIPMAP, &[]),
    Entry::missing("OES_sample_variables", Two, Core),
    Entry::missing("OES_shader_multisample_interpolation", Two, Core),
    Entry::webgl1_core(
        STANDARD_DERIVATIVES,
        &[(
            "FRAGMENT_SHADER_DERIVATIVE_HINT_OES",
            super::hints::DERIVATIVE,
        )],
    ),
    Entry {
        name: FLOAT_TEXTURE,
        profile: One,
        requires: Core,
        semantics: Semantics::FloatTexture(FloatPrecision::Full),
    },
    Entry {
        name: FLOAT_TEXTURE_LINEAR,
        profile: Both,
        requires: Features(F::FLOAT32_FILTERABLE),
        semantics: Semantics::FloatTextureLinear(FloatPrecision::Full),
    },
    Entry {
        name: HALF_FLOAT_TEXTURE,
        profile: One,
        requires: Core,
        semantics: Semantics::FloatTexture(FloatPrecision::Half),
    },
    Entry {
        name: HALF_FLOAT_TEXTURE_LINEAR,
        profile: One,
        requires: Core,
        semantics: Semantics::FloatTextureLinear(FloatPrecision::Half),
    },
    Entry::webgl1_core(OES_VERTEX_ARRAY, &[("VERTEX_ARRAY_BINDING_OES", 0x85b5)]),
    Entry::missing("OVR_multiview2", Two, Multiview),
    Entry::missing(
        "WEBGL_blend_func_extended",
        Both,
        Features(F::DUAL_SOURCE_BLENDING),
    ),
    Entry::missing("WEBGL_clip_cull_distance", Two, Features(F::CLIP_DISTANCES)),
    Entry::missing(
        "WEBGL_color_buffer_float",
        One,
        Features(F::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES),
    ),
    Entry::missing(
        "WEBGL_compressed_texture_astc",
        Both,
        Features(F::TEXTURE_COMPRESSION_ASTC),
    ),
    Entry::missing(
        "WEBGL_compressed_texture_etc",
        Both,
        Features(F::TEXTURE_COMPRESSION_ETC2),
    ),
    // In WebGL 2 ETC1 must be withheld when ETC2 is unavailable.
    Entry::missing(
        "WEBGL_compressed_texture_etc1",
        Both,
        Features(F::TEXTURE_COMPRESSION_ETC2),
    ),
    Entry::missing("WEBGL_compressed_texture_pvrtc", Both, NoNativePath),
    Entry::bc("WEBGL_compressed_texture_s3tc", S3TC),
    Entry::bc("WEBGL_compressed_texture_s3tc_srgb", S3TC_SRGB),
    Entry {
        name: DEBUG_RENDERER,
        profile: Both,
        requires: Core,
        semantics: Semantics::DebugRenderer,
    },
    Entry::missing("WEBGL_debug_shaders", Both, Core),
    Entry {
        name: DEPTH_TEXTURE,
        profile: One,
        // Ordinary samplers read the current native depth through an R32Float
        // view, which must support both NEAREST and LINEAR on the live device.
        requires: Features(F::FLOAT32_FILTERABLE),
        semantics: Semantics::DepthTexture,
    },
    Entry::missing("WEBGL_draw_buffers", One, DrawBuffers),
    Entry::missing("WEBGL_draw_instanced_base_vertex_base_instance", Two, Core),
    Entry {
        name: "WEBGL_lose_context",
        profile: Both,
        requires: Core,
        semantics: Semantics::Constants(&[]),
    },
    Entry::missing("WEBGL_multi_draw", Both, Core),
    Entry::missing(
        "WEBGL_multi_draw_instanced_base_vertex_base_instance",
        Two,
        Core,
    ),
    Entry::missing("WEBGL_polygon_mode", Both, Features(F::POLYGON_MODE_LINE)),
    Entry::missing("WEBGL_provoking_vertex", Two, NoNativePath),
    Entry::missing(
        "WEBGL_render_shared_exponent",
        Two,
        Features(F::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES),
    ),
    Entry::missing("WEBGL_shader_pixel_local_storage", Two, NoNativePath),
    Entry::missing("WEBGL_stencil_texturing", Two, Core),
];

/// Optional features to request from a host-owned adapter. Enumeration still
/// checks which features were actually enabled on the resulting device.
pub fn extension_device_features() -> F {
    CATALOG.iter().fold(F::empty(), |enabled, entry| {
        match (entry.semantics, entry.requires) {
            (Semantics::Missing, _) => enabled,
            (_, Features(required)) => enabled | required,
            _ => enabled,
        }
    })
}

#[derive(Default)]
pub(super) struct ExtensionState {
    enabled: BTreeSet<&'static str>,
    unmasked_renderer: Option<(String, String)>,
}

impl ExtensionState {
    fn offered(&self, profile: Profile, device: &wgpu::Device, entry: &Entry) -> bool {
        if matches!(
            (entry.profile, profile),
            (One, Profile::WebGl2) | (Two, Profile::WebGl1)
        ) {
            return false;
        }
        match entry.semantics {
            Semantics::Missing => return false,
            Semantics::DebugRenderer if self.unmasked_renderer.is_none() => return false,
            Semantics::FloatTexture(precision) if !precision.supported(profile, device, false) => {
                return false;
            },
            Semantics::FloatTextureLinear(precision) if !precision.supported(profile, device, true) => {
                return false;
            },
            _ => {},
        }
        match entry.requires {
            Core => true,
            Features(required) => {
                device.features().contains(required)
                    && match entry.semantics {
                        Semantics::Compressed(formats) => formats.iter().all(|format| {
                            format
                                .native
                                .guaranteed_format_features(device.features())
                                .allowed_usages
                                .contains(
                                    wgpu::TextureUsages::TEXTURE_BINDING
                                        | wgpu::TextureUsages::COPY_SRC
                                        | wgpu::TextureUsages::COPY_DST,
                                )
                        }),
                        Semantics::DepthTexture => super::formats::legacy_depth_supported(device),
                        _ => true,
                    }
            },
            DrawBuffers => device.limits().max_color_attachments >= 4,
            Multiview => {
                device.features().contains(F::MULTIVIEW)
                    && device.limits().max_texture_array_layers >= 2
            },
            // The device alone does not expose adapter downlevel metadata.
            // Keep these prerequisites unsatisfied until the host transports them.
            Downlevel(required) => wgpu::DownlevelFlags::empty().contains(required),
            NoNativePath => false,
        }
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.enabled.contains(name)
    }

    pub(super) fn reset(&mut self) {
        self.enabled.clear();
    }

    pub(super) fn block_format(&self, gl: u32) -> Option<BlockFormat> {
        self.block_formats().find(|format| format.gl == gl)
    }

    fn block_formats(&self) -> impl Iterator<Item = BlockFormat> + '_ {
        CATALOG
            .iter()
            .filter(|entry| self.has(entry.name))
            .flat_map(|entry| {
                match entry.semantics {
                    Semantics::Compressed(formats) => formats,
                    _ => &[],
                }
                .iter()
                .copied()
            })
    }

    pub(super) fn compressed_formats(&self) -> Reply {
        Reply::UIntList(self.block_formats().map(|format| format.gl).collect())
    }

    pub(super) fn unmasked_parameter(&self, name: u32) -> Result<Reply, WebGlError> {
        let (vendor, renderer) = self
            .unmasked_renderer
            .as_ref()
            .filter(|_| self.has(DEBUG_RENDERER))
            .ok_or(WebGlError::InvalidEnum)?;
        Ok(Reply::Text(
            if name == 0x9245 { vendor } else { renderer }.clone(),
        ))
    }
}

impl WebGlContext {
    /// The host may opt into reporting its renderer strings. By default these
    /// identifying strings are not exposed to page content.
    pub fn with_unmasked_renderer(mut self, vendor: String, renderer: String) -> Self {
        self.extensions.unmasked_renderer = Some((vendor, renderer));
        self
    }

    pub(super) fn supported_extensions(&self) -> Reply {
        Reply::Extensions(
            CATALOG
                .iter()
                .filter(|entry| {
                    self.extensions
                        .offered(self.profile, &self.canvas.device, entry)
                })
                .map(|entry| entry.name.to_owned())
                .collect(),
        )
    }

    pub(super) fn has_legacy_depth_textures(&self) -> bool {
        self.profile == Profile::WebGl1 && self.extensions.has(DEPTH_TEXTURE)
    }

    pub(super) fn has_float_filtering(&self, precision: FloatPrecision) -> bool {
        match precision {
            FloatPrecision::Full => self.extensions.has(FLOAT_TEXTURE_LINEAR),
            FloatPrecision::Half => {
                self.profile == Profile::WebGl2 || self.extensions.has(HALF_FLOAT_TEXTURE_LINEAR)
            },
        }
    }

    pub(super) fn enable_extension(&mut self, name: &str) -> Reply {
        let Some(entry) = CATALOG.iter().find(|entry| {
            name.eq_ignore_ascii_case(entry.name)
                && self
                    .extensions
                    .offered(self.profile, &self.canvas.device, entry)
        }) else {
            return Reply::Null;
        };
        self.extensions.enabled.insert(entry.name);
        let constants = match entry.semantics {
            Semantics::Compressed(formats) => formats
                .iter()
                .map(|format| (format.name.to_owned(), format.gl))
                .collect(),
            Semantics::DebugRenderer => vec![
                ("UNMASKED_VENDOR_WEBGL".to_owned(), 0x9245),
                ("UNMASKED_RENDERER_WEBGL".to_owned(), 0x9246),
            ],
            Semantics::IndexUint => Vec::new(),
            Semantics::DepthTexture => vec![("UNSIGNED_INT_24_8_WEBGL".to_owned(), 0x84fa)],
            Semantics::FloatTexture(FloatPrecision::Half) => {
                vec![("HALF_FLOAT_OES".to_owned(), HALF_FLOAT_OES)]
            },
            Semantics::FloatTexture(FloatPrecision::Full) | Semantics::FloatTextureLinear(_) => {
                Vec::new()
            },
            Semantics::Constants(constants) => constants.iter().map(|&(name, value)| (name.to_owned(), value)).collect(),
            Semantics::Missing => unreachable!(),
        };
        Reply::Extension {
            name: entry.name.to_owned(),
            constants,
        }
    }

    pub(super) fn has_vertex_arrays(&self) -> bool {
        self.profile == Profile::WebGl2 || self.extensions.has(OES_VERTEX_ARRAY)
    }

    pub(super) fn has_instancing(&self) -> bool {
        self.profile == Profile::WebGl2 || self.extensions.has(ANGLE_INSTANCING)
    }
}

#[cfg(test)]
#[test]
fn legacy_depth_textures_require_filtering_on_the_enabled_device() {
    let mut context = super::test_support::make_context(4, 4);
    assert!(extension_device_features().contains(F::FLOAT32_FILTERABLE));
    assert!(!context.canvas.device.features().contains(F::FLOAT32_FILTERABLE));
    let Reply::Extensions(offered) = context.supported_extensions() else {
        panic!("missing extension list");
    };
    assert!(!offered.iter().any(|name| name == DEPTH_TEXTURE));
    assert_eq!(context.enable_extension(DEPTH_TEXTURE), Reply::Null);
    assert!(!context.has_legacy_depth_textures());
}
