/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::HashMap;

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Capability, Decoration, Dim, ImageFormat, ImageOperands, StorageClass, Word};

use crate::ast::{
    Expr, ExternalDecl, SamplerClass, SamplerDimension, SamplerType, StorageQualifier,
    TranslationUnit,
};
use crate::constructors::ConstructorShape;
use crate::reflect;
use crate::validate::ShaderStage;

use super::{
    Ctx, LoweringError, StageTypes, classify_arg_kind, glsl_std_450_id, lower_expr,
    spv_type_for_kind,
};

mod integer;
mod query;

#[derive(Clone, Copy)]
pub(super) struct SamplerBinding {
    pub(super) image_var: Word,
    pub(super) sampler_var: Word,
    integer_index: u32,
    image_type: Word,
    sampled_image_type: Word,
    ty: SamplerType,
    array_size_function: Option<Word>,
    mip_sizes: Option<(Word, u32)>,
}

pub(super) fn register(
    b: &mut Builder,
    tu: &TranslationUnit,
    types: StageTypes,
    type_sampler: Word,
    plan: Option<&reflect::LinkedProgramPlan>,
) -> Result<HashMap<String, SamplerBinding>, LoweringError> {
    let reflection;
    let layout = if let Some(plan) = plan {
        &plan.samplers
    } else {
        reflection = reflect::reflect(tu, ShaderStage::Vertex);
        &reflection.samplers
    };
    let mut bindings = HashMap::new();
    let mut array_size_functions = HashMap::new();
    let mut integer_state = None;
    let mip_sizes = plan
        .and_then(|plan| plan.mip_sizes.as_ref())
        .map(|table| (table, query::register_size_table(b, types, table)));
    if !layout.is_empty() {
        b.capability(Capability::ImageQuery);
    }
    for decl in &tu.decls {
        let ExternalDecl::Global(global) = decl else {
            continue;
        };
        if global.storage != StorageQualifier::Uniform {
            continue;
        }
        let Some(ty) = global.ty.kind.sampler_type() else {
            continue;
        };
        let Some((index, slot)) = layout
            .iter()
            .enumerate()
            .find(|(_, slot)| slot.name == global.name)
        else {
            return Err(unsupported("sampler has no linked binding"));
        };
        let component = match ty.class {
            SamplerClass::Float | SamplerClass::Depth => types.float_types[0],
            SamplerClass::Sint => types.int_types[0],
            SamplerClass::Uint => types.uint_types[0],
        };
        let integer = is_integer(ty.class);
        let (dim, arrayed) = match ty.dimension {
            SamplerDimension::D2 => (Dim::Dim2D, 0),
            // WGSL textureLoad has no cube overload. Use the six original
            // layers directly, in GL face order, without converting texels.
            SamplerDimension::Cube if integer => (Dim::Dim2D, 1),
            SamplerDimension::Cube => (Dim::DimCube, 0),
            SamplerDimension::D3 => (Dim::Dim3D, 0),
            SamplerDimension::D2Array => (Dim::Dim2D, 1),
        };
        let depth = u32::from(ty.class == SamplerClass::Depth);
        let image_type = b.type_image(
            component,
            dim,
            depth,
            arrayed,
            0,
            1,
            ImageFormat::Unknown,
            None,
        );
        let image_var = binding_variable(b, image_type, slot.descriptor_set, slot.image_binding);
        let integer_slot = |slot: &reflect::SamplerBinding| {
            slot.kind
                .sampler_type()
                .is_some_and(|ty| is_integer(ty.class))
        };
        let (sampler_var, integer_index) = if integer {
            let var = *integer_state.get_or_insert_with(|| {
                let slots = layout.iter().filter(|slot| integer_slot(slot));
                let first = slots.clone().next().expect("integer sampler");
                let pointer = integer::state_pointer(b, types, slots.count());
                let var = b.variable(pointer, None, StorageClass::Uniform, None);
                decorate_binding(b, var, first.descriptor_set, first.sampler_binding);
                var
            });
            (
                var,
                layout[..index]
                    .iter()
                    .filter(|slot| integer_slot(slot))
                    .count() as u32,
            )
        } else {
            (
                binding_variable(b, type_sampler, slot.descriptor_set, slot.sampler_binding),
                0,
            )
        };
        let array_size_function = if arrayed == 1 {
            let function = match array_size_functions.get(&image_type).copied() {
                Some(function) => function,
                None => {
                    let function = query::emit_array_size_helper(b, image_type, types.int_types)?;
                    array_size_functions.insert(image_type, function);
                    function
                },
            };
            Some(function)
        } else {
            None
        };
        bindings.insert(
            global.name.clone(),
            SamplerBinding {
                image_var,
                sampler_var,
                integer_index,
                image_type,
                sampled_image_type: b.type_sampled_image(image_type),
                ty,
                array_size_function,
                mip_sizes: mip_sizes.and_then(|(table, var)| {
                    table
                        .samplers
                        .iter()
                        .position(|&sampler| sampler == index)
                        .map(|row| (var, row as u32 * reflect::MipSizeTable::LEVELS))
                }),
            },
        );
    }
    Ok(bindings)
}

fn binding_variable(b: &mut Builder, ty: Word, set: u32, binding: u32) -> Word {
    let pointer = b.type_pointer(None, StorageClass::UniformConstant, ty);
    let var = b.variable(pointer, None, StorageClass::UniformConstant, None);
    decorate_binding(b, var, set, binding);
    var
}

fn decorate_binding(b: &mut Builder, var: Word, set: u32, binding: u32) {
    b.decorate(var, Decoration::DescriptorSet, [Operand::LiteralBit32(set)]);
    b.decorate(var, Decoration::Binding, [Operand::LiteralBit32(binding)]);
}

fn is_integer(class: SamplerClass) -> bool {
    matches!(class, SamplerClass::Sint | SamplerClass::Uint)
}

impl SamplerBinding {
    fn image(self, ctx: &mut Ctx) -> Result<Word, LoweringError> {
        ctx.b
            .load(self.image_type, None, self.image_var, None, [])
            .map_err(build_error)
    }

    pub(super) fn sampled_image(self, ctx: &mut Ctx) -> Result<Word, LoweringError> {
        let image = self.image(ctx)?;
        let sampler = ctx
            .b
            .load(ctx.type_sampler, None, self.sampler_var, None, [])
            .map_err(build_error)?;
        ctx.b
            .sampled_image(self.sampled_image_type, None, image, sampler)
            .map_err(build_error)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Implicit,
    Explicit,
    Gradient,
}

pub(super) fn lower_call(
    ctx: &mut Ctx,
    name: &str,
    args: &[Expr],
) -> Option<Result<Word, LoweringError>> {
    let (level, projected) = match (ctx.version, name) {
        (100, "texture2D" | "textureCube") | (300, "texture") => (Level::Implicit, false),
        (100, "texture2DLod" | "textureCubeLod") | (300, "textureLod") => (Level::Explicit, false),
        (100, "texture2DProj") | (300, "textureProj") => (Level::Implicit, true),
        (100, "texture2DProjLod") | (300, "textureProjLod") => (Level::Explicit, true),
        (100, "texture2DLodEXT" | "textureCubeLodEXT") => (Level::Explicit, false),
        (100, "texture2DProjLodEXT") => (Level::Explicit, true),
        (100, "texture2DGradEXT" | "textureCubeGradEXT") => (Level::Gradient, false),
        (100, "texture2DProjGradEXT") => (Level::Gradient, true),
        (300, "textureGrad") => (Level::Gradient, false),
        (300, "textureProjGrad") => (Level::Gradient, true),
        (300, "texelFetch" | "texelFetchOffset") => return Some(query::fetch(ctx, args)),
        (300, "textureSize") => return Some(query::size(ctx, args)),
        _ => return None,
    };
    Some(sample(ctx, args, level, projected))
}

fn sample(
    ctx: &mut Ctx,
    args: &[Expr],
    level: Level,
    projected: bool,
) -> Result<Word, LoweringError> {
    let [texture, coordinate, rest @ ..] = args else {
        return Err(unsupported(
            "texture lookup needs a sampler and coordinates",
        ));
    };
    let sampler = sampler_binding(ctx, texture)?;
    let shadow = sampler.ty.class == SamplerClass::Depth;
    if is_integer(sampler.ty.class) {
        return integer::sample(ctx, sampler, coordinate, rest, level, projected);
    }
    if shadow && (level == Level::Gradient || (level == Level::Implicit && !rest.is_empty())) {
        return Err(unsupported(
            "shadow texture bias or gradients have no native WGSL comparison operation",
        ));
    }
    if shadow
        && level == Level::Explicit
        && !matches!(rest, [Expr::FloatLit { value, .. }] if *value == 0.0)
    {
        return Err(unsupported(
            "WGSL explicit shadow comparison supports only level zero",
        ));
    }
    let sampled_image = sampler.sampled_image(ctx)?;
    let (coordinate, depth) = sample_coordinates(ctx, sampler.ty, coordinate, projected)?;
    let result = spv_type_for_kind(ctx, sampler.ty.result_kind()).expect("sampler result type");
    let params = match (level, rest) {
        (Level::Explicit, [lod]) => Some((
            ImageOperands::LOD,
            vec![Operand::IdRef(lower_expr(ctx, lod)?)],
        )),
        (Level::Gradient, [x, y]) => Some((
            ImageOperands::GRAD,
            vec![
                Operand::IdRef(lower_expr(ctx, x)?),
                Operand::IdRef(lower_expr(ctx, y)?),
            ],
        )),
        (Level::Implicit, []) if ctx.stage == ShaderStage::Vertex => {
            let zero = ctx.b.constant_bit32(ctx.type_float, 0);
            Some((ImageOperands::LOD, vec![Operand::IdRef(zero)]))
        },
        (Level::Implicit, []) => None,
        (Level::Implicit, [bias]) if ctx.stage == ShaderStage::Fragment => Some((
            ImageOperands::BIAS,
            vec![Operand::IdRef(lower_expr(ctx, bias)?)],
        )),
        _ => {
            return Err(unsupported(
                "invalid texture level, gradient, or vertex-stage bias",
            ));
        },
    };
    match (params, depth) {
        (Some((mask, operands)), Some(depth)) if mask == ImageOperands::LOD => {
            ctx.b.image_sample_dref_explicit_lod(
                result,
                None,
                sampled_image,
                coordinate,
                depth,
                mask,
                operands,
            )
        },
        (Some((mask, operands)), None) if mask != ImageOperands::BIAS => ctx
            .b
            .image_sample_explicit_lod(result, None, sampled_image, coordinate, mask, operands),
        (Some((mask, operands)), None) => ctx.b.image_sample_implicit_lod(
            result,
            None,
            sampled_image,
            coordinate,
            Some(mask),
            operands,
        ),
        (None, Some(depth)) => ctx.b.image_sample_dref_implicit_lod(
            result,
            None,
            sampled_image,
            coordinate,
            depth,
            None,
            [],
        ),
        (None, None) => {
            ctx.b
                .image_sample_implicit_lod(result, None, sampled_image, coordinate, None, [])
        },
        _ => return Err(unsupported("invalid comparison sampling operands")),
    }
    .map_err(build_error)
}

fn sample_coordinates(
    ctx: &mut Ctx,
    sampler: SamplerType,
    coordinate: &Expr,
    projected: bool,
) -> Result<(Word, Option<Word>), LoweringError> {
    let shadow = sampler.class == SamplerClass::Depth;
    let array = sampler.dimension == SamplerDimension::D2Array;
    let value = lower_expr(ctx, coordinate)?;
    if !shadow && !array && !projected {
        return Ok((value, None));
    }
    let width = if sampler.dimension == SamplerDimension::D2 {
        2
    } else {
        3
    };
    let float = ctx.type_float;
    let divisor = if projected {
        let Some(ConstructorShape::Vector { width, .. }) =
            classify_arg_kind(ctx, coordinate).and_then(ConstructorShape::of)
        else {
            return Err(unsupported(
                "projective texture coordinates must be a vector",
            ));
        };
        Some(
            ctx.b
                .composite_extract(float, None, value, [width - 1])
                .map_err(build_error)?,
        )
    } else {
        None
    };
    let mut component = |index| {
        let element = ctx
            .b
            .composite_extract(float, None, value, [index])
            .map_err(build_error)?;
        match divisor {
            Some(divisor) => ctx
                .b
                .f_div(float, None, element, divisor)
                .map_err(build_error),
            None => Ok(element),
        }
    };
    let mut components = (0..width)
        .map(&mut component)
        .collect::<Result<Vec<_>, _>>()?;
    let depth = if shadow {
        Some(component(width)?)
    } else {
        None
    };
    if array {
        // ESSL rounds the layer before clamping. Naga's SPIR-V importer
        // converts the appended layer to i32, so round explicitly first.
        let half = ctx.b.constant_bit32(float, 0.5_f32.to_bits());
        let shifted = ctx
            .b
            .f_add(float, None, components[2], half)
            .map_err(build_error)?;
        let set = glsl_std_450_id(ctx);
        components[2] = ctx
            .b
            .ext_inst(float, None, set, 8, [Operand::IdRef(shifted)])
            .map_err(build_error)?;
    }
    let coord_ty = if width == 2 {
        ctx.type_vec2
    } else {
        ctx.type_vec3
    };
    let coordinate = ctx
        .b
        .composite_construct(coord_ty, None, components)
        .map_err(build_error)?;
    Ok((coordinate, depth))
}

fn sampler_binding(ctx: &Ctx, expr: &Expr) -> Result<SamplerBinding, LoweringError> {
    if let Expr::Ident { name, .. } = expr
        && !ctx.fn_params.contains_key(name)
        && super::lookup_local(ctx, name).is_none()
        && let Some(binding) = ctx.samplers.get(name).copied()
    {
        return Ok(binding);
    }
    Err(unsupported(
        "texture operation needs a registered sampler uniform",
    ))
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}

fn unsupported(what: &str) -> LoweringError {
    LoweringError::UnsupportedShape { what: what.into() }
}

pub(super) use query::complete_array_size_helpers;
