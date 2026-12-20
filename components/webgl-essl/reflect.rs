use std::collections::HashSet;
use std::ops::Range;

use crate::PreparedShader;
use crate::ast::{
    ExternalDecl, GlobalDecl, PrecisionQualifier, StorageQualifier, TranslationUnit, TypeKind,
};
use crate::span::Span;
use crate::validate::ShaderStage;

mod activity;
mod sampler_queries;
pub use sampler_queries::{MipSizeTable, SamplerBinding};
pub(crate) mod std140;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkedProgramPlan {
    pub(crate) point_coord: Option<u32>,
    pub(crate) point_raster: bool,
    pub(crate) uniforms: Vec<LinkedUniform>,
    pub(crate) varyings: Vec<LinkedVarying>,
    pub(crate) samplers: Vec<SamplerBinding>,
    pub(crate) mip_sizes: Option<MipSizeTable>,
    pub(crate) named_blocks: std140::LinkedBlocks,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkedUniform {
    pub(crate) name: String,
    pub(crate) kind: TypeKind,
    pub(crate) array_length: Option<u32>,
    pub(crate) member_index: Option<u32>,
    pub(crate) shape: UniformShape,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum UniformShape {
    Value(TypeKind),
    Structure {
        name: Option<String>,
        fields: Vec<(String, UniformShape)>,
    },
}

impl UniformShape {
    pub(crate) fn resolve(kind: TypeKind, tu: &TranslationUnit) -> Option<Self> {
        let TypeKind::Struct(index) = kind else {
            return Some(Self::Value(kind));
        };
        let decl = tu
            .decls
            .iter()
            .filter_map(|decl| match decl {
                ExternalDecl::Struct(decl) => Some(decl),
                _ => None,
            })
            .nth(index as usize)?;
        let fields = decl
            .fields
            .iter()
            .map(|field| Some((field.name.clone(), Self::resolve(field.ty.kind, tu)?)))
            .collect::<Option<_>>()?;
        Some(Self::Structure {
            name: decl.name.clone(),
            fields,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedVarying {
    pub name: String,
    pub kind: TypeKind,
    pub location: u32,
    pub array_length: Option<u32>,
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
    pub size: u32,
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
    Builtin,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkedProgramReflection {
    pub attributes: Vec<InputBinding>,
    pub uniforms: Vec<LinkedUniformLayout>,
    pub uniform_block_size: u32,
    pub varyings: Vec<LinkedVarying>,
    pub samplers: Vec<SamplerBinding>,
    pub sampler_stages: Vec<[bool; 2]>,
    pub mip_sizes: Option<MipSizeTable>,
    pub fragment_float_precision: Option<PrecisionQualifier>,
    pub active_attributes: Vec<ActiveAttribute>,
    pub active_uniforms: Vec<ActiveUniform>,
    pub fragment_outputs: Vec<OutputBinding>,
    pub legacy_color_output: bool,
    pub uniform_blocks: Vec<UniformBlockBinding>,
    pub block_uniforms: Vec<ActiveBlockUniform>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniformBlockBinding {
    pub name: String,
    pub shader_binding: u32,
    pub byte_size: u32,
    pub referenced_by_vertex: bool,
    pub referenced_by_fragment: bool,
    pub uniform_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBlockUniform {
    pub name: String,
    pub kind: TypeKind,
    pub size: u32,
    pub block_index: u32,
    pub byte_offset: u32,
    pub array_stride: Option<u32>,
    pub matrix_stride: Option<u32>,
    pub row_major: bool,
}

impl LinkedProgramPlan {
    pub(crate) fn build(
        vertex: &PreparedShader,
        fragment: &PreparedShader,
        vertex_blocks: Vec<std140::BlockLayout>,
        fragment_blocks: Vec<std140::BlockLayout>,
    ) -> Result<Self, ()> {
        let vertex_uses = &vertex.reachable_globals;
        let fragment_uses = &fragment.reachable_globals;
        let vertex = &vertex.tu;
        let fragment = &fragment.tu;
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
            if input.kind != output.kind
                || input.array_length != output.array_length
                || (input.array_length.is_some()
                    && varying_interpolation(vertex, &output.name)
                        != varying_interpolation(fragment, &input.name))
            {
                return Err(());
            }
        }
        for output in &vr.outputs {
            if fr.inputs.iter().any(|input| input.name == output.name) {
                varyings.push(LinkedVarying {
                    name: output.name.clone(),
                    kind: output.kind,
                    location: output.location,
                    array_length: output.array_length,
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
                let shape = UniformShape::resolve(kind, tu).ok_or(())?;
                if let Some(existing) = uniforms.iter().find(|item| item.name == *name) {
                    if existing.shape != shape || existing.array_length != global.array_length {
                        return Err(());
                    }
                } else {
                    let member_index = (uniform_block_slot_for(kind) > 0
                        || matches!(kind, TypeKind::Struct(_)))
                    .then(|| uniforms.iter().filter(|u| u.member_index.is_some()).count() as u32);
                    uniforms.push(LinkedUniform {
                        name: name.clone(),
                        kind,
                        array_length: global.array_length,
                        member_index,
                        shape,
                    });
                }
            }
        }
        let mut samplers = Vec::new();
        for uniform in &uniforms {
            if uniform.kind.sampler_type().is_some() {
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
        sampler_queries::share_integer_state(&mut samplers);
        let first_block_binding = 1 + 2 * samplers.len() as u32;
        let mip_sizes = sampler_queries::reflect([vertex, fragment], &samplers, first_block_binding);
        let named_blocks = std140::LinkedBlocks::link(
            vertex_blocks,
            fragment_blocks,
            vertex_uses,
            fragment_uses,
            first_block_binding + u32::from(mip_sizes.is_some()),
        )?;
        let point_coord = crate::lower::points::coord_location(fragment, &vr);
        Ok(Self {
            point_coord,
            point_raster: point_coord.is_some() || crate::lower::uses_input(vertex, "gl_PointSize"),
            uniforms,
            varyings,
            samplers,
            mip_sizes,
            named_blocks,
        })
    }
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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProgramReflection {
    pub inputs: Vec<InputBinding>,
    pub outputs: Vec<OutputBinding>,
    pub uniforms: Vec<UniformBinding>,
    pub samplers: Vec<SamplerBinding>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputBinding {
    pub name: String,
    pub kind: TypeKind,
    pub location: u32,
    pub explicit_location: bool,
    pub array_length: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputBinding {
    pub name: String,
    pub kind: TypeKind,
    pub location: u32,
    pub array_length: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UniformBinding {
    pub name: String,
    pub kind: TypeKind,
    pub member_index: u32,
}


pub fn reflect(tu: &TranslationUnit, stage: ShaderStage) -> ProgramReflection {
    let mut r = ProgramReflection::default();
    let mut inputs = Locations::new(tu, stage, StorageQualifier::In);
    let mut outputs = Locations::new(tu, stage, StorageQualifier::Out);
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
            if let Some(location) = inputs.assign(g) {
                r.inputs.push(InputBinding {
                    name: g.name.clone(),
                    kind: g.ty.kind,
                    location,
                    explicit_location: g.location.is_some(),
                    array_length: g.array_length,
                });
            }
            continue;
        }
        if is_output {
            if let Some(location) = outputs.assign(g) {
                r.outputs.push(OutputBinding {
                    name: g.name.clone(),
                    kind: g.ty.kind,
                    location,
                    array_length: g.array_length,
                });
            }
            continue;
        }
        if g.storage == StorageQualifier::Uniform {
            match g.ty.kind {
                kind if kind.sampler_type().is_some() => {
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
                },
            }
        }
    }

    if stage == ShaderStage::Fragment && !has_user_fragment_outs {
        r.outputs.push(OutputBinding {
            name: "gl_FragColor".into(),
            kind: TypeKind::Vec4,
            location: 0,
            array_length: None,
        });
    }

    sampler_queries::share_integer_state(&mut r.samplers);
    r
}

fn varying_interpolation(tu: &TranslationUnit, name: &str) -> Option<StorageQualifier> {
    tu.decls
        .iter()
        .find_map(|declaration| match declaration {
            ExternalDecl::Global(global) if global.name == name => global.interpolation,
            _ => None,
        })
        .filter(|&qualifier| qualifier != StorageQualifier::Smooth)
}

pub(crate) fn location_span_for(kind: TypeKind) -> u32 {
    match kind {
        TypeKind::Float
        | TypeKind::Int
        | TypeKind::Uint
        | TypeKind::Uvec2
        | TypeKind::Uvec3
        | TypeKind::Uvec4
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
        _ => kind.matrix_dimensions().map_or(0, |(columns, _)| columns),
    }
}

pub(crate) fn global_location_span(global: &GlobalDecl) -> u32 {
    location_span_for(global.ty.kind).saturating_mul(global.array_length.unwrap_or(1))
}

struct Locations {
    occupied: Vec<Range<u32>>,
}

impl Locations {
    fn new(tu: &TranslationUnit, stage: ShaderStage, storage: StorageQualifier) -> Self {
        let mut explicit = Vec::new();
        if matches!(
            (stage, storage),
            (ShaderStage::Vertex, StorageQualifier::In)
                | (ShaderStage::Fragment, StorageQualifier::Out)
        ) {
            for d in &tu.decls {
                if let ExternalDecl::Global(g) = d
                    && g.storage == storage
                    && let Some(start) = g.location
                    && let Some(end) = start.checked_add(global_location_span(g))
                {
                    explicit.push(start..end);
                }
            }
        }
        explicit.sort_unstable_by_key(|range| range.start);
        Self { occupied: explicit }
    }

    fn assign(&mut self, decl: &GlobalDecl) -> Option<u32> {
        let count = global_location_span(decl);
        if count == 0 {
            return None;
        }
        if let Some(authored) = decl.location {
            return Some(authored);
        }
        let mut start = 0u32;
        let mut insert_at = 0;
        for reserved in &self.occupied {
            if reserved.start >= start.checked_add(count)? {
                break;
            }
            start = start.max(reserved.end);
            insert_at += 1;
        }
        self.occupied
            .insert(insert_at, start..start.checked_add(count)?);
        Some(start)
    }
}

pub(crate) fn uniform_block_slot_for(kind: TypeKind) -> u32 {
    match kind {
        TypeKind::Float
        | TypeKind::Int
        | TypeKind::Uint
        | TypeKind::Uvec2
        | TypeKind::Uvec3
        | TypeKind::Uvec4
        | TypeKind::Bool
        | TypeKind::Bvec2
        | TypeKind::Bvec3
        | TypeKind::Bvec4
        | TypeKind::Vec2
        | TypeKind::Vec3
        | TypeKind::Vec4
        | TypeKind::Ivec2
        | TypeKind::Ivec3
        | TypeKind::Ivec4 => 1,
        _ => u32::from(kind.matrix_dimensions().is_some()),
    }
}
