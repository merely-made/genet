/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! External buffer ABI for declared ESSL uniform blocks. This is std140,
//! independent of the backend's private storage for `uniform*` setters.

use std::collections::{HashMap, HashSet};

use crate::ast::{
    ExternalDecl, MatrixOrder, PrecisionQualifier, StructDecl, StructField, TranslationUnit,
    TypeKind,
};
use crate::lower::{LoweringError, fold_interface_dimensions};
use crate::shader_constants::ShaderConstants;
use crate::span::Span;
use crate::validate::ShaderStage;

use super::{ActiveBlockUniform, UniformBlockBinding};

// These are the limits in the default wgpu profile used by the standalone
// compiler. WebGL also checks the actual device's binding limits at link.
const MAX_BLOCK_BYTES: u32 = 64 * 1024;
const MAX_STAGE_BLOCKS: u32 = 12;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BlockLayout {
    pub name: String,
    pub instance: Option<String>,
    pub instance_span: Option<Span>,
    pub array_length: Option<u32>,
    pub byte_size: u32,
    pub members: Vec<MemberLayout>,
}

impl BlockLayout {
    pub fn used_by(&self, reachable: &HashSet<Span>) -> bool {
        match self.instance_span {
            Some(span) => reachable.contains(&span),
            None => self
                .members
                .iter()
                .any(|member| reachable.contains(&member.name_span)),
        }
    }

    pub fn matches_stage(&self, other: &Self) -> bool {
        self.instance.is_some() == other.instance.is_some()
            && self.array_length == other.array_length
            && same_members(&self.members, &other.members)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MemberLayout {
    pub name: String,
    pub name_span: Span,
    pub byte_offset: u32,
    pub layout: TypeLayout,
    precision: Option<PrecisionQualifier>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TypeLayout {
    pub kind: TypeKind,
    pub size: u32,
    pub order: MatrixOrder,
    pub shape: Shape,
    alignment: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    Value,
    Array {
        length: u32,
        stride: u32,
        element: Box<TypeLayout>,
    },
    Structure {
        tag: Option<String>,
        fields: Vec<MemberLayout>,
    },
}

fn same_members(left: &[MemberLayout], right: &[MemberLayout]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            left.name == right.name
                && left.precision == right.precision
                && same_type(&left.layout, &right.layout)
        })
}

fn same_type(left: &TypeLayout, right: &TypeLayout) -> bool {
    if left.order != right.order {
        return false;
    }
    match (&left.shape, &right.shape) {
        (Shape::Value, Shape::Value) => left.kind == right.kind,
        (
            Shape::Array {
                length: a,
                element: l,
                ..
            },
            Shape::Array {
                length: b,
                element: r,
                ..
            },
        ) => a == b && same_type(l, r),
        (Shape::Structure { tag: a, fields: l }, Shape::Structure { tag: b, fields: r }) => {
            a == b && same_members(l, r)
        },
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct Defaults {
    float: Option<PrecisionQualifier>,
    integer: PrecisionQualifier,
}

impl Defaults {
    fn new(stage: ShaderStage) -> Self {
        match stage {
            ShaderStage::Vertex => Self {
                float: Some(PrecisionQualifier::High),
                integer: PrecisionQualifier::High,
            },
            ShaderStage::Fragment => Self {
                float: None,
                integer: PrecisionQualifier::Medium,
            },
        }
    }

    fn resolve(self, field: &StructField) -> Option<PrecisionQualifier> {
        match field.ty.kind {
            TypeKind::Int
            | TypeKind::Uint
            | TypeKind::Ivec2
            | TypeKind::Ivec3
            | TypeKind::Ivec4
            | TypeKind::Uvec2
            | TypeKind::Uvec3
            | TypeKind::Uvec4 => field.precision.or(Some(self.integer)),
            TypeKind::Float | TypeKind::Vec2 | TypeKind::Vec3 | TypeKind::Vec4 => {
                field.precision.or(self.float)
            },
            matrix if matrix.matrix_dimensions().is_some() => field.precision.or(self.float),
            _ => None,
        }
    }
}

pub(crate) fn blocks(
    tu: &TranslationUnit,
    stage: ShaderStage,
    types: &HashMap<Span, TypeKind>,
    builtin_constants: ShaderConstants,
) -> Result<Vec<BlockLayout>, LoweringError> {
    if !tu
        .decls
        .iter()
        .any(|declaration| matches!(declaration, ExternalDecl::UniformBlock(_)))
    {
        return Ok(Vec::new());
    }
    let dimensions = fold_interface_dimensions(tu, types, builtin_constants)?;
    let mut resolver = Resolver {
        dimensions: &dimensions,
        structs: Vec::new(),
    };
    let mut defaults = Defaults::new(stage);
    let mut blocks = Vec::new();
    for declaration in &tu.decls {
        match declaration {
            ExternalDecl::Precision(precision) => match precision.ty.kind {
                TypeKind::Float => defaults.float = Some(precision.qualifier),
                TypeKind::Int => defaults.integer = precision.qualifier,
                _ => {},
            },
            ExternalDecl::Struct(declaration) => resolver.structs.push((declaration, defaults)),
            ExternalDecl::UniformBlock(block) => {
                let fields = block.members.iter().map(|member| {
                    (
                        &member.field,
                        member.matrix_order.unwrap_or(block.matrix_order),
                    )
                });
                let (members, byte_size) = resolver.members(fields, defaults)?;
                let array_length = match &block.instance {
                    Some(instance) => resolver.dimension(&instance.array_length)?,
                    None => None,
                };
                if byte_size > MAX_BLOCK_BYTES || array_length.unwrap_or(1) > MAX_STAGE_BLOCKS {
                    return Err(layout_error(
                        "uniform block exceeds the available size or binding count",
                    ));
                }
                blocks.push(BlockLayout {
                    name: block.name.clone(),
                    instance: block
                        .instance
                        .as_ref()
                        .map(|instance| instance.name.clone()),
                    instance_span: block.instance.as_ref().map(|instance| instance.name_span),
                    array_length,
                    byte_size,
                    members,
                });
            },
            _ => {},
        }
    }
    Ok(blocks)
}

pub(crate) fn standalone(
    tu: &TranslationUnit,
    stage: ShaderStage,
    types: &HashMap<Span, TypeKind>,
    first_binding: u32,
    builtin_constants: ShaderConstants,
) -> Result<Vec<StageBlockBinding>, LoweringError> {
    let mut next = first_binding;
    let mut result = Vec::new();
    for layout in blocks(tu, stage, types, builtin_constants)? {
        let first_binding = next;
        next = next
            .checked_add(layout.array_length.unwrap_or(1))
            .ok_or_else(overflow)?;
        result.push(StageBlockBinding {
            layout,
            first_binding,
        });
    }
    Ok(result)
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StageBlockBinding {
    pub layout: BlockLayout,
    pub first_binding: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LinkedBlocks {
    vertex: Vec<StageBlockBinding>,
    fragment: Vec<StageBlockBinding>,
    active: Vec<ReflectedBlock>,
}

#[derive(Debug, Clone, PartialEq)]
struct ReflectedBlock {
    layout: BlockLayout,
    first_binding: u32,
    stages: [bool; 2],
}

impl LinkedBlocks {
    pub fn link(
        vertex: Vec<BlockLayout>,
        fragment: Vec<BlockLayout>,
        vertex_uses: &HashSet<Span>,
        fragment_uses: &HashSet<Span>,
        first_binding: u32,
    ) -> Result<Self, ()> {
        let mut names: Vec<ReflectedBlock> = Vec::new();
        let mut next = first_binding;
        let model = [(vertex, vertex_uses), (fragment, fragment_uses)];
        let mut bindings = [Vec::new(), Vec::new()];
        for (stage, (blocks, reachable)) in model.into_iter().enumerate() {
            let mut active_count = 0;
            for block in blocks {
                let used = block.used_by(reachable);
                if used {
                    active_count += block.array_length.unwrap_or(1);
                    if active_count > MAX_STAGE_BLOCKS {
                        return Err(());
                    }
                }
                let binding = if let Some(previous) = names
                    .iter_mut()
                    .find(|candidate| candidate.layout.name == block.name)
                {
                    if !previous.layout.matches_stage(&block) {
                        return Err(());
                    }
                    previous.stages[stage] = used;
                    previous.first_binding
                } else {
                    let binding = next;
                    next = next
                        .checked_add(block.array_length.unwrap_or(1))
                        .ok_or(())?;
                    let mut stages = [false; 2];
                    stages[stage] = used;
                    names.push(ReflectedBlock {
                        layout: block.clone(),
                        first_binding: binding,
                        stages,
                    });
                    binding
                };
                bindings[stage].push(StageBlockBinding {
                    layout: block,
                    first_binding: binding,
                });
            }
        }
        let [vertex, fragment] = bindings;
        Ok(Self {
            vertex,
            fragment,
            active: names
                .into_iter()
                .filter(|block| block.stages.contains(&true))
                .collect(),
        })
    }

    pub fn stage(&self, stage: ShaderStage) -> &[StageBlockBinding] {
        match stage {
            ShaderStage::Vertex => &self.vertex,
            ShaderStage::Fragment => &self.fragment,
        }
    }

    pub fn reflect(
        &self,
        first_uniform_index: u32,
    ) -> (Vec<UniformBlockBinding>, Vec<ActiveBlockUniform>) {
        let mut blocks = Vec::new();
        let mut uniforms = Vec::new();
        for block in &self.active {
            let layout = &block.layout;
            let index = blocks.len() as u32;
            let before = uniforms.len() as u32;
            for member in &layout.members {
                let name = if layout.instance.is_some() {
                    format!("{}.{}", layout.name, member.name)
                } else {
                    member.name.clone()
                };
                record_leaf_uniforms(
                    &mut uniforms,
                    &member.layout,
                    name,
                    member.byte_offset,
                    index,
                );
            }
            let after = uniforms.len() as u32;
            let uniform_indices: Vec<_> = (before..after)
                .map(|index| first_uniform_index + index)
                .collect();
            for element in 0..layout.array_length.unwrap_or(1) {
                let name = if layout.array_length.is_some() {
                    format!("{}[{element}]", layout.name)
                } else {
                    layout.name.clone()
                };
                blocks.push(UniformBlockBinding {
                    name,
                    shader_binding: block.first_binding + element,
                    byte_size: layout.byte_size,
                    referenced_by_vertex: block.stages[0],
                    referenced_by_fragment: block.stages[1],
                    uniform_indices: uniform_indices.clone(),
                });
            }
        }
        (blocks, uniforms)
    }
}

fn record_leaf_uniforms(
    uniforms: &mut Vec<ActiveBlockUniform>,
    layout: &TypeLayout,
    name: String,
    byte_offset: u32,
    block_index: u32,
) {
    match &layout.shape {
        Shape::Value => uniforms.push(active_leaf(layout, name, byte_offset, block_index, 1, None)),
        Shape::Structure { fields, .. } => {
            for field in fields {
                record_leaf_uniforms(
                    uniforms,
                    &field.layout,
                    format!("{name}.{}", field.name),
                    byte_offset + field.byte_offset,
                    block_index,
                );
            }
        },
        Shape::Array {
            length,
            stride,
            element,
        } => {
            if matches!(element.shape, Shape::Value) {
                uniforms.push(active_leaf(
                    element,
                    format!("{name}[0]"),
                    byte_offset,
                    block_index,
                    *length,
                    Some(*stride),
                ));
            } else {
                for index in 0..*length {
                    record_leaf_uniforms(
                        uniforms,
                        element,
                        format!("{name}[{index}]"),
                        byte_offset + index * stride,
                        block_index,
                    );
                }
            }
        },
    }
}

fn active_leaf(
    layout: &TypeLayout,
    name: String,
    byte_offset: u32,
    block_index: u32,
    size: u32,
    array_stride: Option<u32>,
) -> ActiveBlockUniform {
    let matrix = layout.kind.matrix_dimensions().is_some();
    ActiveBlockUniform {
        name,
        kind: layout.kind,
        size,
        block_index,
        byte_offset,
        array_stride,
        matrix_stride: matrix.then_some(16),
        row_major: matrix && layout.order == MatrixOrder::RowMajor,
    }
}

struct Resolver<'a> {
    dimensions: &'a HashMap<Span, u32>,
    structs: Vec<(&'a StructDecl, Defaults)>,
}

impl Resolver<'_> {
    fn dimension(&self, bound: &Option<crate::ast::Expr>) -> Result<Option<u32>, LoweringError> {
        bound
            .as_ref()
            .map(|expr| {
                self.dimensions
                    .get(&expr.span())
                    .copied()
                    .ok_or_else(|| layout_error("missing checked array dimension"))
            })
            .transpose()
    }

    fn members<'a>(
        &self,
        fields: impl Iterator<Item = (&'a StructField, MatrixOrder)>,
        defaults: Defaults,
    ) -> Result<(Vec<MemberLayout>, u32), LoweringError> {
        let mut offset = 0;
        let mut members = Vec::new();
        for (field, order) in fields {
            let mut layout = self.element(field.ty.kind, order)?;
            if let Some(length) = self.dimension(&field.array_length)? {
                let stride = aligned(layout.size, 16)?;
                layout = TypeLayout {
                    kind: layout.kind,
                    size: stride.checked_mul(length).ok_or_else(overflow)?,
                    alignment: 16,
                    order,
                    shape: Shape::Array {
                        length,
                        stride,
                        element: Box::new(layout),
                    },
                };
            }
            let precision = defaults.resolve(field);
            let byte_offset = aligned(offset, layout.alignment)?;
            offset = byte_offset.checked_add(layout.size).ok_or_else(overflow)?;
            members.push(MemberLayout {
                name: field.name.clone(),
                name_span: field.name_span,
                byte_offset,
                layout,
                precision,
            });
        }
        Ok((members, aligned(offset, 16)?))
    }

    fn element(&self, kind: TypeKind, order: MatrixOrder) -> Result<TypeLayout, LoweringError> {
        let (size, alignment, shape) = match kind {
            TypeKind::Struct(index) => {
                let (decl, defaults) = self
                    .structs
                    .get(index as usize)
                    .ok_or_else(|| layout_error("unknown uniform block structure"))?;
                let (fields, size) =
                    self.members(decl.fields.iter().map(|field| (field, order)), *defaults)?;
                (
                    size,
                    16,
                    Shape::Structure {
                        tag: decl.name.clone(),
                        fields,
                    },
                )
            },
            TypeKind::Bool | TypeKind::Int | TypeKind::Uint | TypeKind::Float => {
                (4, 4, Shape::Value)
            },
            TypeKind::Vec2 | TypeKind::Ivec2 | TypeKind::Uvec2 | TypeKind::Bvec2 => {
                (8, 8, Shape::Value)
            },
            TypeKind::Vec3 | TypeKind::Ivec3 | TypeKind::Uvec3 | TypeKind::Bvec3 => {
                (12, 16, Shape::Value)
            },
            TypeKind::Vec4 | TypeKind::Ivec4 | TypeKind::Uvec4 | TypeKind::Bvec4 => {
                (16, 16, Shape::Value)
            },
            _ => {
                let (columns, rows) = kind.matrix_dimensions().ok_or_else(|| {
                    layout_error("uniform block values must be numeric, Boolean or structure types")
                })?;
                let lanes = if order == MatrixOrder::RowMajor {
                    rows
                } else {
                    columns
                };
                (16 * lanes, 16, Shape::Value)
            },
        };
        Ok(TypeLayout {
            kind,
            size,
            order,
            shape,
            alignment,
        })
    }
}

fn aligned(value: u32, alignment: u32) -> Result<u32, LoweringError> {
    Ok(value.checked_add(alignment - 1).ok_or_else(overflow)? / alignment * alignment)
}

fn layout_error(what: &str) -> LoweringError {
    LoweringError::UnsupportedShape { what: what.into() }
}

fn overflow() -> LoweringError {
    layout_error("std140 layout size overflows")
}
