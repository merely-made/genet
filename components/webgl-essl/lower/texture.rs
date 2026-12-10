/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use rspirv::dr::Operand;
use rspirv::spirv::{ImageOperands, Word};

use crate::ast::Expr;
use crate::validate::ShaderStage;

use super::{Ctx, LoweringError, lower_expr};

pub(super) fn sample(
    ctx: &mut Ctx,
    args: &[Expr],
    explicit_level: bool,
) -> Result<Word, LoweringError> {
    let [texture, coord, rest @ ..] = args else {
        return Err(LoweringError::UnsupportedShape {
            what: "texture lookup needs a sampler and coordinates".into(),
        });
    };
    let sampled_image = lower_expr(ctx, texture)?;
    let coord = lower_expr(ctx, coord)?;
    let result = if explicit_level || ctx.stage == ShaderStage::Vertex {
        let lod = match (explicit_level, rest) {
            (true, [lod]) => lower_expr(ctx, lod)?,
            (false, []) => ctx.b.constant_bit32(ctx.type_float, 0),
            _ => {
                return Err(LoweringError::UnsupportedShape {
                    what: "invalid texture lookup level or vertex-stage bias".into(),
                });
            },
        };
        ctx.b.image_sample_explicit_lod(
            ctx.type_vec4,
            None,
            sampled_image,
            coord,
            ImageOperands::LOD,
            [Operand::IdRef(lod)],
        )
    } else {
        let (image_operands, operands) = match rest {
            [] => (None, Vec::new()),
            [bias] => (
                Some(ImageOperands::BIAS),
                vec![Operand::IdRef(lower_expr(ctx, bias)?)],
            ),
            _ => {
                return Err(LoweringError::UnsupportedShape {
                    what: "too many texture lookup arguments".into(),
                });
            },
        };
        ctx.b.image_sample_implicit_lod(
            ctx.type_vec4,
            None,
            sampled_image,
            coord,
            image_operands,
            operands,
        )
    };
    result.map_err(|error| LoweringError::SpirvBuild(format!("{error:?}")))
}
