// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Decoration, Word};

use crate::ast::{Expr, TranslationUnit, TypeKind};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};
use crate::{FragmentWindow, Span};

use super::{Ctx, LoweringError, lower_expr, spv_type_for_kind};

pub(super) fn uses_input(tu: &TranslationUnit, name: &str) -> bool {
    struct Use<'name> {
        name: &'name str,
        found: bool,
    }

    impl<'tree> Visitor<'tree> for Use<'_> {
        fn visit_expr(&mut self, expr: &'tree Expr, visit: Visit) -> Walk {
            if visit == Visit::Pre && matches!(expr, Expr::Ident { name, .. } if name == self.name)
            {
                self.found = true;
            }
            if self.found {
                Walk::Skip
            } else {
                Walk::Continue
            }
        }
    }

    let mut usage = Use { name, found: false };
    walk_translation_unit(&mut usage, tu);
    usage.found
}

#[derive(Default)]
pub(super) struct WindowConstants {
    y_scale: Option<Word>,
    y_bias: Option<Word>,
    depth_near: Option<Word>,
    depth_far: Option<Word>,
}

pub(super) fn depth_range(ctx: &mut Ctx) -> Result<Word, LoweringError> {
    use crate::DepthRangeOverrides;
    let [near, far] = [
        window_constant(
            &mut ctx.b,
            ctx.type_float,
            &mut ctx.fragment_window.depth_near,
            DepthRangeOverrides::NEAR_ID,
            "webgl_depth_near",
            0.0,
        ),
        window_constant(
            &mut ctx.b,
            ctx.type_float,
            &mut ctx.fragment_window.depth_far,
            DepthRangeOverrides::FAR_ID,
            "webgl_depth_far",
            1.0,
        ),
    ];
    let index = ctx.struct_name_to_idx[crate::ast::DEPTH_RANGE_TYPE];
    let structure = ctx.struct_types[index as usize].as_ref().expect("depth range type").type_id;
    (|| {
        let diff = ctx.b.f_sub(ctx.type_float, None, far, near)?;
        ctx.b
            .composite_construct(structure, None, [near, far, diff])
    })()
    .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))
}

pub(super) fn has_depth_range(module: &naga::Module) -> bool {
    module
        .overrides
        .iter()
        .any(|(_, constant)| constant.id == Some(crate::DepthRangeOverrides::NEAR_ID))
}

fn window_constant(
    b: &mut Builder,
    ty: Word,
    cached: &mut Option<Word>,
    id: u16,
    name: &str,
    default: f32,
) -> Word {
    *cached.get_or_insert_with(|| {
        let var = b.spec_constant_bit32(ty, default.to_bits());
        b.name(var, name);
        b.decorate(var, Decoration::SpecId, [Operand::LiteralBit32(id.into())]);
        var
    })
}

fn y_scale(ctx: &mut Ctx) -> Word {
    window_constant(
        &mut ctx.b,
        ctx.type_float,
        &mut ctx.fragment_window.y_scale,
        FragmentWindow::Y_SCALE_ID,
        "webgl_window_y_scale",
        -1.0,
    )
}

pub(super) fn gl_position(ctx: &mut Ctx, raw: Word) -> Result<Word, LoweringError> {
    let scale = y_scale(ctx);
    let bias = window_constant(
        &mut ctx.b,
        ctx.type_float,
        &mut ctx.fragment_window.y_bias,
        FragmentWindow::Y_BIAS_ID,
        "webgl_window_y_bias",
        0.0,
    );
    let b = &mut ctx.b;
    (|| {
        let y = b.composite_extract(ctx.type_float, None, raw, [1])?;
        let scaled = b.f_mul(ctx.type_float, None, y, scale)?;
        let y = b.f_add(ctx.type_float, None, scaled, bias)?;
        // X, depth, and reciprocal W already use the native fragment-position
        // convention. Vertex GL-to-WebGPU clip-depth correction runs separately.
        b.composite_insert(ctx.type_vec4, None, y, raw, [1])
    })()
    .map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))
}

pub(super) fn derivative(
    ctx: &mut Ctx,
    name: &str,
    args: &[Expr],
    span: Span,
) -> Result<Word, LoweringError> {
    let ([arg], Some(&kind)) = (args, ctx.types.get(&span)) else {
        return Err(LoweringError::UnsupportedShape {
            what: format!("invalid arguments to derivative builtin `{name}`"),
        });
    };
    let ty = spv_type_for_kind(ctx, kind).ok_or_else(|| LoweringError::UnsupportedShape {
        what: format!("derivative of {kind:?}"),
    })?;
    let value = lower_expr(ctx, arg)?;
    let result = match name {
        "dFdx" => ctx.b.d_pdx(ty, None, value),
        "dFdy" => {
            let scale = y_scale(ctx);
            ctx.b.d_pdy(ty, None, value).and_then(|dy| {
                if kind == TypeKind::Float {
                    ctx.b.f_mul(ty, None, dy, scale)
                } else {
                    ctx.b.vector_times_scalar(ty, None, dy, scale)
                }
            })
        },
        "fwidth" => ctx.b.fwidth(ty, None, value),
        _ => unreachable!("checked derivative builtin"),
    };
    result.map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))
}

pub(super) fn overrides(module: &naga::Module) -> FragmentWindow {
    let mut usage = FragmentWindow::default();
    for (_, constant) in module.overrides.iter() {
        match constant.id {
            Some(FragmentWindow::Y_SCALE_ID) => usage.y_scale = true,
            Some(FragmentWindow::Y_BIAS_ID) => usage.y_bias = true,
            _ => (),
        }
    }
    usage
}
