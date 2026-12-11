// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{Decoration, Word};

use crate::ast::{Expr, FRAG_COORD, TranslationUnit, TypeKind};
use crate::visit::{Visit, Visitor, Walk, walk_translation_unit};
use crate::{FragmentWindow, Span};

use super::{Ctx, LoweringError, lower_expr, spv_type_for_kind};

pub(super) fn uses_position(tu: &TranslationUnit) -> bool {
    struct Use(bool);

    impl<'tree> Visitor<'tree> for Use {
        fn visit_expr(&mut self, expr: &'tree Expr, visit: Visit) -> Walk {
            if visit == Visit::Pre && matches!(expr, Expr::Ident { name, .. } if name == FRAG_COORD)
            {
                self.0 = true;
            }
            if self.0 { Walk::Skip } else { Walk::Continue }
        }
    }

    let mut usage = Use(false);
    walk_translation_unit(&mut usage, tu);
    usage.0
}

#[derive(Default)]
pub(super) struct WindowConstants {
    y_scale: Option<Word>,
    y_bias: Option<Word>,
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
