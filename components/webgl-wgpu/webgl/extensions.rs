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

mod blocks;
use blocks::{BPTC, RGTC, S3TC, S3TC_SRGB};

pub(super) const ANISOTROPIC: &str = "EXT_texture_filter_anisotropic";
pub(super) const OFFSET_CLAMP: &str = "EXT_polygon_offset_clamp";
pub(super) const DEPTH_CLAMP: &str = "EXT_depth_clamp";
pub(super) const POLYGON_MODE: &str = "WEBGL_polygon_mode";
pub(super) const FLOAT_COLOR: &str = "EXT_color_buffer_float";
pub(super) const HALF_COLOR: &str = "EXT_color_buffer_half_float";
pub(super) const LEGACY_FLOAT_COLOR: &str = "WEBGL_color_buffer_float";
pub(super) const FLOAT_BLEND: &str = "EXT_float_blend";
pub(super) const WEBGL_DRAW_BUFFERS: &str = "WEBGL_draw_buffers";
pub(super) const SHADER_TEXTURE_LOD: &str = "EXT_shader_texture_lod";
pub(super) const DEBUG_SHADERS: &str = "WEBGL_debug_shaders";

#[derive(Clone, Copy)]
enum Semantics {
    Missing,
    IndexUint,
    LegacyDrawBuffers,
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
        Self {
            name,
            profile: One,
            requires: Core,
            semantics: Semantics::Constants(constants),
        }
    }

    const fn both(
        name: &'static str,
        requires: Requires,
        constants: &'static [(&'static str, u32)],
    ) -> Self {
        Self {
            name,
            profile: Both,
            requires,
            semantics: Semantics::Constants(constants),
        }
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
    Entry {
        name: FLOAT_COLOR,
        profile: Two,
        // R/RG/RGBA float attachments are core. The packed target is not.
        requires: Features(F::RG11B10UFLOAT_RENDERABLE),
        semantics: Semantics::Constants(&[]),
    },
    Entry::both(
        HALF_COLOR,
        Core,
        &[
            ("RGBA16F_EXT", 0x881a),
            ("RGB16F_EXT", 0x881b),
            ("FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT", 0x8211),
            ("UNSIGNED_NORMALIZED_EXT", 0x8c17),
        ],
    ),
    Entry::missing(
        "EXT_conservative_depth",
        Two,
        Features(F::SHADER_EARLY_DEPTH_TEST),
    ),
    Entry::both(
        DEPTH_CLAMP,
        Features(F::DEPTH_CLIP_CONTROL),
        &[("DEPTH_CLAMP_EXT", 0x864f)],
    ),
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
    Entry::both(FLOAT_BLEND, Features(F::FLOAT32_BLENDABLE), &[]),
    // WGSL fragment depth is native on the same device as WebGL 2 core.
    Entry::webgl1_core(FRAG_DEPTH, &[]),
    Entry::both(
        OFFSET_CLAMP,
        Downlevel(wgpu::DownlevelFlags::DEPTH_BIAS_CLAMP),
        &[("POLYGON_OFFSET_CLAMP_EXT", 0x8e1b)],
    ),
    Entry::missing(
        "EXT_render_snorm",
        Two,
        Features(F::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES),
    ),
    Entry::webgl1_core(SHADER_TEXTURE_LOD, &[]),
    Entry::missing("EXT_sRGB", One, Core),
    Entry::bc("EXT_texture_compression_bptc", BPTC),
    Entry::bc("EXT_texture_compression_rgtc", RGTC),
    Entry::both(
        ANISOTROPIC,
        Downlevel(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING),
        &[
            ("TEXTURE_MAX_ANISOTROPY_EXT", 0x84fe),
            ("MAX_TEXTURE_MAX_ANISOTROPY_EXT", 0x84ff),
        ],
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
    Entry::webgl1_core(
        LEGACY_FLOAT_COLOR,
        &[
            ("RGBA32F_EXT", 0x8814),
            ("FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT", 0x8211),
            ("UNSIGNED_NORMALIZED_EXT", 0x8c17),
        ],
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
    Entry::both(DEBUG_SHADERS, Core, &[]),
    Entry {
        name: DEPTH_TEXTURE,
        profile: One,
        // Ordinary samplers read the current native depth through an R32Float
        // view, which must support both NEAREST and LINEAR on the live device.
        requires: Features(F::FLOAT32_FILTERABLE),
        semantics: Semantics::DepthTexture,
    },
    Entry {
        name: WEBGL_DRAW_BUFFERS,
        profile: One,
        requires: DrawBuffers,
        semantics: Semantics::LegacyDrawBuffers,
    },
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
    Entry::both(
        POLYGON_MODE,
        Features(F::POLYGON_MODE_LINE),
        &[
            ("POLYGON_MODE_WEBGL", 0x0b40),
            ("POLYGON_OFFSET_LINE_WEBGL", 0x2a02),
            ("LINE_WEBGL", 0x1b01),
            ("FILL_WEBGL", 0x1b02),
        ],
    ),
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
    downlevel: Option<wgpu::DownlevelFlags>,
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
            DrawBuffers => super::framebuffers::draw_buffer_limit(device) >= 4,
            Multiview => {
                device.features().contains(F::MULTIVIEW)
                    && device.limits().max_texture_array_layers >= 2
            },
            Downlevel(required) => self.downlevel.is_some_and(|flags| flags.contains(required)),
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
    /// Supply the flags of the adapter which created this context's device.
    /// A device-only caller cannot assume optional downlevel capabilities.
    pub fn with_adapter_flags(mut self, flags: wgpu::DownlevelFlags) -> Self {
        self.extensions.downlevel = Some(flags);
        self
    }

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
        // Enabling an OES texture extension implicitly enables its color
        // counterpart when supported. Float32 color enables float blending.
        let implied = match entry.name {
            FLOAT_TEXTURE => Some(LEGACY_FLOAT_COLOR),
            HALF_FLOAT_TEXTURE => Some(HALF_COLOR),
            LEGACY_FLOAT_COLOR | FLOAT_COLOR => Some(FLOAT_BLEND),
            _ => None,
        };
        if let Some(name) = implied
            && !self.extensions.has(name)
        {
            self.enable_extension(name);
        }
        let constants = match entry.semantics {
            Semantics::Compressed(formats) => formats
                .iter()
                .map(|format| (format.name.to_owned(), format.gl))
                .collect(),
            Semantics::DebugRenderer => vec![
                ("UNMASKED_VENDOR_WEBGL".to_owned(), 0x9245),
                ("UNMASKED_RENDERER_WEBGL".to_owned(), 0x9246),
            ],
            Semantics::LegacyDrawBuffers => {
                let mut values = vec![
                    ("MAX_COLOR_ATTACHMENTS_WEBGL".to_owned(), 0x8cdf),
                    ("MAX_DRAW_BUFFERS_WEBGL".to_owned(), 0x8824),
                ];
                for i in 0..16 {
                    values.push((format!("COLOR_ATTACHMENT{i}_WEBGL"), 0x8ce0 + i));
                    values.push((format!("DRAW_BUFFER{i}_WEBGL"), 0x8825 + i));
                }
                values
            },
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
mod tests;
