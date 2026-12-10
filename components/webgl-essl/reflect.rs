/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Program reflection layer over a parsed [`TranslationUnit`].
//!
//! `webgl-essl`'s lowering and a consumer like `webgl-wgpu`'s
//! pipeline builder both walk the same global decls in source
//! order to assign `@location(N)` / descriptor bindings. This
//! module exposes those decisions as a stable, query-friendly
//! [`ProgramReflection`] without re-running the full lowering.
//! Consumers use it to derive vertex-buffer layouts, bind-group
//! layouts, and uniform offsets from the same ESSL source the
//! lowering will compile.
//!
//! The layout rules here MUST match what `lower.rs` emits;
//! receipts in `tests/reflect_alignment.rs` cross-check the
//! @location(N) decorations the lowering produces against
//! [`reflect`]'s assignments.

use std::collections::HashSet;

use crate::PreparedShader;
use crate::ast::{ExternalDecl, PrecisionQualifier, StorageQualifier, TranslationUnit, TypeKind};
use crate::span::Span;
use crate::validate::ShaderStage;

/// One immutable layout decision shared by both stages of a linked program.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkedProgramPlan {
    pub(crate) uniforms: Vec<LinkedUniform>,
    pub(crate) varyings: Vec<LinkedVarying>,
    pub(crate) samplers: Vec<SamplerBinding>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkedUniform {
    pub(crate) name: String,
    pub(crate) kind: TypeKind,
    pub(crate) array_length: Option<u32>,
    pub(crate) member_index: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedVarying {
    pub name: String,
    pub kind: TypeKind,
    pub location: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedUniformLayout {
    pub name: String,
    pub kind: TypeKind,
    pub member_index: u32,
    pub byte_offset: u32,
    pub byte_size: u32,
    pub array_length: Option<u32>,
    pub array_stride: Option<u32>,
    pub matrix_stride: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveAttribute {
    pub name: String,
    pub kind: TypeKind,
    pub location: u32,
    pub size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveUniform {
    pub name: String,
    pub kind: TypeKind,
    /// Size reported by an active-uniform query, in shader elements.
    pub size: u32,
    /// Declared array length (including one-element arrays), when applicable.
    pub array_length: Option<u32>,
    pub storage: UniformStorage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UniformStorage {
    Block {
        member_index: u32,
        byte_offset: u32,
        array_stride: Option<u32>,
        matrix_stride: Option<u32>,
    },
    Sampler {
        sampler_index: u32,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkedProgramReflection {
    /// Physical shader resources, preserving the linked storage layout.
    pub attributes: Vec<InputBinding>,
    pub uniforms: Vec<LinkedUniformLayout>,
    pub uniform_block_size: u32,
    pub varyings: Vec<LinkedVarying>,
    pub samplers: Vec<SamplerBinding>,
    pub fragment_float_precision: Option<PrecisionQualifier>,
    /// Statically reachable declarations, referencing the physical layout above.
    pub active_attributes: Vec<ActiveAttribute>,
    pub active_uniforms: Vec<ActiveUniform>,
    /// Written user-defined fragment outputs and their emitted locations.
    pub fragment_outputs: Vec<OutputBinding>,
}

impl LinkedProgramReflection {
    pub(crate) fn record_activity(
        &mut self,
        vertex: &PreparedShader,
        fragment: &PreparedShader,
        plan: &LinkedProgramPlan,
    ) {
        let active_attributes = reachable_names(&vertex.tu, &vertex.reachable_globals, |storage| {
            matches!(storage, StorageQualifier::Attribute | StorageQualifier::In)
        });
        self.active_attributes = self
            .attributes
            .iter()
            .filter(|attribute| active_attributes.contains(attribute.name.as_str()))
            .map(|attribute| ActiveAttribute {
                name: attribute.name.clone(),
                kind: attribute.kind,
                location: attribute.location,
                size: 1,
            })
            .collect();

        let uniforms = |storage| storage == StorageQualifier::Uniform;
        let mut active_uniforms = reachable_names(&vertex.tu, &vertex.reachable_globals, uniforms);
        active_uniforms.extend(reachable_names(
            &fragment.tu,
            &fragment.reachable_globals,
            uniforms,
        ));
        self.active_uniforms = plan
            .uniforms
            .iter()
            .filter(|uniform| active_uniforms.contains(uniform.name.as_str()))
            .filter_map(|uniform| {
                // The query identity comes from the linked emitted block or
                // linked sampler binding, never a parallel location allocator.
                let storage = if uniform.member_index.is_some() {
                    let layout = self
                        .uniforms
                        .iter()
                        .find(|layout| layout.name == uniform.name)?;
                    UniformStorage::Block {
                        member_index: layout.member_index,
                        byte_offset: layout.byte_offset,
                        array_stride: layout.array_stride,
                        matrix_stride: layout.matrix_stride,
                    }
                } else {
                    let index = self
                        .samplers
                        .iter()
                        .position(|sampler| sampler.name == uniform.name)?;
                    UniformStorage::Sampler {
                        sampler_index: index as u32,
                    }
                };
                let size = uniform.array_length.map_or(1, |length| {
                    array_extent(vertex, &uniform.name)
                        .max(array_extent(fragment, &uniform.name))
                        .clamp(1, length)
                });
                Some(ActiveUniform {
                    name: if uniform.array_length.is_some() {
                        format!("{}[0]", uniform.name)
                    } else {
                        uniform.name.clone()
                    },
                    kind: uniform.kind,
                    size,
                    array_length: uniform.array_length,
                    storage,
                })
            })
            .collect();

        let active_outputs =
            reachable_names(&fragment.tu, &fragment.reachable_globals, |storage| {
                storage == StorageQualifier::Out
            });
        self.fragment_outputs = reflect(&fragment.tu, fragment.stage)
            .outputs
            .into_iter()
            .filter(|output| active_outputs.contains(output.name.as_str()))
            .collect();
    }
}

impl LinkedProgramPlan {
    /// Build shared ordering from vertex then fragment declarations and match
    /// varyings by name, independent of declaration order in either stage.
    pub(crate) fn build(
        vertex: &TranslationUnit,
        fragment: &TranslationUnit,
        fragment_uses: &HashSet<Span>,
    ) -> Result<Self, ()> {
        let vr = reflect(vertex, ShaderStage::Vertex);
        let mut fr = reflect(fragment, ShaderStage::Fragment);
        let active_inputs = reachable_names(fragment, fragment_uses, |storage| {
            matches!(storage, StorageQualifier::In | StorageQualifier::Varying)
        });
        fr.inputs
            .retain(|input| active_inputs.contains(input.name.as_str()));
        let mut varyings = Vec::new();
        for input in &fr.inputs {
            let output = vr
                .outputs
                .iter()
                .find(|output| output.name == input.name)
                .ok_or(())?;
            if input.kind != output.kind {
                return Err(());
            }
        }
        for output in &vr.outputs {
            if fr.inputs.iter().any(|input| input.name == output.name) {
                varyings.push(LinkedVarying {
                    name: output.name.clone(),
                    kind: output.kind,
                    location: output.location,
                });
            }
        }

        let mut uniforms: Vec<LinkedUniform> = Vec::new();
        for tu in [vertex, fragment] {
            for decl in &tu.decls {
                let ExternalDecl::Global(global) = decl else {
                    continue;
                };
                if global.storage != StorageQualifier::Uniform {
                    continue;
                }
                let name = &global.name;
                let kind = global.ty.kind;
                if let Some(existing) = uniforms.iter().find(|item| item.name == *name) {
                    if existing.kind != kind || existing.array_length != global.array_length {
                        return Err(());
                    }
                } else {
                    let member_index = (uniform_block_slot_for(kind) > 0).then(|| {
                        uniforms.iter().filter(|u| u.member_index.is_some()).count() as u32
                    });
                    uniforms.push(LinkedUniform {
                        name: name.clone(),
                        kind,
                        array_length: global.array_length,
                        member_index,
                    });
                }
            }
        }
        let mut samplers = Vec::new();
        for uniform in &uniforms {
            if matches!(uniform.kind, TypeKind::Sampler2D | TypeKind::SamplerCube) {
                let image_binding = 1 + 2 * samplers.len() as u32;
                samplers.push(SamplerBinding {
                    name: uniform.name.clone(),
                    kind: uniform.kind,
                    image_binding,
                    sampler_binding: image_binding + 1,
                    descriptor_set: 0,
                });
            }
        }
        Ok(Self {
            uniforms,
            varyings,
            samplers,
        })
    }
}

fn array_extent(shader: &PreparedShader, name: &str) -> u32 {
    shader
        .tu
        .decls
        .iter()
        .find_map(|decl| match decl {
            ExternalDecl::Global(global)
                if global.name == name && global.storage == StorageQualifier::Uniform =>
            {
                shader.reachable_array_sizes.get(&global.name_span).copied()
            },
            _ => None,
        })
        .unwrap_or(0)
}

pub(crate) fn reachable_names<'a>(
    tu: &'a TranslationUnit,
    references: &HashSet<Span>,
    qualifies: impl Fn(StorageQualifier) -> bool,
) -> HashSet<&'a str> {
    tu.decls
        .iter()
        .filter_map(|decl| match decl {
            ExternalDecl::Global(global)
                if references.contains(&global.name_span) && qualifies(global.storage) =>
            {
                Some(global.name.as_str())
            },
            _ => None,
        })
        .collect()
}

/// Everything a consumer needs to wire up vertex buffers,
/// bind groups, and pipeline layouts without re-parsing the
/// ESSL source itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProgramReflection {
    /// Stage inputs in source order. For Vertex, these are
    /// the `attribute` / `in` decls; for Fragment, the
    /// `varying` / `in` decls. Each one's `location` matches
    /// the SPIR-V `@location(N)` the lowering emits.
    pub inputs: Vec<InputBinding>,
    /// Stage outputs in source order. For Vertex, these are
    /// the `varying` / `out` decls; for Fragment under ESSL
    /// 3.00, the user-declared `out` decls. ESSL 1.00
    /// fragments use the implicit `gl_FragColor` output —
    /// rendered as a one-entry list with name `"gl_FragColor"`
    /// at `location: 0`.
    pub outputs: Vec<OutputBinding>,
    /// Non-sampler uniforms in source order. Each carries the
    /// member index it occupies inside the per-shader uniform
    /// `Block` struct (`@binding(0)` of `@group(0)`).
    pub uniforms: Vec<UniformBinding>,
    /// Sampler uniforms in source order. The image and
    /// sampler variables take consecutive bindings starting at
    /// `1` (the uniform Block reserves `0` when present —
    /// otherwise still skipped for shape consistency).
    pub samplers: Vec<SamplerBinding>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputBinding {
    pub name: String,
    pub kind: TypeKind,
    /// First Location consumed. Matrix kinds consume
    /// `column_count(kind)` consecutive Locations.
    pub location: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputBinding {
    pub name: String,
    pub kind: TypeKind,
    pub location: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UniformBinding {
    pub name: String,
    pub kind: TypeKind,
    /// Zero-based index of this uniform inside the per-shader
    /// `Block`-decorated struct.
    pub member_index: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SamplerBinding {
    pub name: String,
    /// `Sampler2D` or `SamplerCube`.
    pub kind: TypeKind,
    /// `@binding(N)` of the image variable.
    pub image_binding: u32,
    /// `@binding(N+1)` of the sampler variable.
    pub sampler_binding: u32,
    /// Always `0` today; webgl-essl emits a single
    /// `@group(0)`.
    pub descriptor_set: u32,
}

/// Build a [`ProgramReflection`] for `tu` at `stage`. Always
/// succeeds — this is a pure layout walk that consults only
/// declared storage qualifiers and types, not main-body
/// semantics. Run validation / typecheck separately if you
/// need ESSL diagnostics.
pub fn reflect(tu: &TranslationUnit, stage: ShaderStage) -> ProgramReflection {
    let mut r = ProgramReflection::default();
    let mut input_loc: u32 = 0;
    let mut output_loc: u32 = 0;
    let mut sampler_binding: u32 = 1;
    let mut uniform_member: u32 = 0;

    let has_user_fragment_outs = stage == ShaderStage::Fragment
        && tu.decls.iter().any(|d| {
            matches!(
                d,
                ExternalDecl::Global(g) if g.storage == StorageQualifier::Out
            )
        });

    for d in &tu.decls {
        let ExternalDecl::Global(g) = d else { continue };
        let is_input = match stage {
            ShaderStage::Vertex => matches!(
                g.storage,
                StorageQualifier::Attribute | StorageQualifier::In
            ),
            ShaderStage::Fragment => {
                matches!(g.storage, StorageQualifier::Varying | StorageQualifier::In)
            },
        };
        let is_output = match stage {
            ShaderStage::Vertex => {
                matches!(g.storage, StorageQualifier::Varying | StorageQualifier::Out)
            },
            ShaderStage::Fragment => g.storage == StorageQualifier::Out,
        };
        if is_input {
            let span = location_span_for(g.ty.kind);
            if span > 0 {
                r.inputs.push(InputBinding {
                    name: g.name.clone(),
                    kind: g.ty.kind,
                    location: input_loc,
                });
                input_loc += span;
            }
            continue;
        }
        if is_output {
            let span = location_span_for(g.ty.kind);
            if span > 0 {
                r.outputs.push(OutputBinding {
                    name: g.name.clone(),
                    kind: g.ty.kind,
                    location: output_loc,
                });
                output_loc += span;
            }
            continue;
        }
        if g.storage == StorageQualifier::Uniform {
            match g.ty.kind {
                TypeKind::Sampler2D | TypeKind::SamplerCube => {
                    r.samplers.push(SamplerBinding {
                        name: g.name.clone(),
                        kind: g.ty.kind,
                        image_binding: sampler_binding,
                        sampler_binding: sampler_binding + 1,
                        descriptor_set: 0,
                    });
                    sampler_binding += 2;
                },
                kind if uniform_block_slot_for(kind) > 0 => {
                    r.uniforms.push(UniformBinding {
                        name: g.name.clone(),
                        kind,
                        member_index: uniform_member,
                    });
                    uniform_member += 1;
                },
                _ => {
                    // Skip types the uniform block can't hold
                    // (Bool, Void, Struct — first cut).
                },
            }
        }
    }

    // ESSL 1.00 fragments use the implicit `gl_FragColor`
    // output at `@location(0)`. Surface it so consumers see a
    // consistent output list regardless of ESSL version.
    if stage == ShaderStage::Fragment && !has_user_fragment_outs {
        r.outputs.push(OutputBinding {
            name: "gl_FragColor".into(),
            kind: TypeKind::Vec4,
            location: 0,
        });
    }

    r
}

/// Number of `@location` slots a kind consumes when used as a
/// stage input or output. Matrix kinds are column-split so
/// they consume one slot per column. Sampler / void / struct
/// kinds aren't location-shaped and return 0.
fn location_span_for(kind: TypeKind) -> u32 {
    match kind {
        TypeKind::Float
        | TypeKind::Int
        | TypeKind::Bool
        | TypeKind::Vec2
        | TypeKind::Vec3
        | TypeKind::Vec4
        | TypeKind::Ivec2
        | TypeKind::Ivec3
        | TypeKind::Ivec4
        | TypeKind::Bvec2
        | TypeKind::Bvec3
        | TypeKind::Bvec4 => 1,
        TypeKind::Mat2 => 2,
        TypeKind::Mat3 => 3,
        TypeKind::Mat4 => 4,
        TypeKind::Void | TypeKind::Sampler2D | TypeKind::SamplerCube | TypeKind::Struct(_) => 0,
    }
}

/// Whether a kind has a slot inside the uniform `Block` struct
/// in `lower.rs`. Returns 1 for the kinds the lowering admits
/// today, 0 otherwise.
pub(crate) fn uniform_block_slot_for(kind: TypeKind) -> u32 {
    match kind {
        TypeKind::Float
        | TypeKind::Int
        | TypeKind::Vec2
        | TypeKind::Vec3
        | TypeKind::Vec4
        | TypeKind::Ivec2
        | TypeKind::Ivec3
        | TypeKind::Ivec4
        | TypeKind::Mat2
        | TypeKind::Mat3
        | TypeKind::Mat4 => 1,
        _ => 0,
    }
}
