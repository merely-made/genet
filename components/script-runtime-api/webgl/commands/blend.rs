// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::BlendCommand;

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    let n = |cx: &mut E::CallCx<'_>, index| number::<E>(cx, index);
    Ok(Command::Blend(match name {
        "blendFunc" => {
            return Ok(Command::BlendFunc {
                src: n(cx, 2)? as u32,
                dst: n(cx, 3)? as u32,
            });
        },
        "blendFuncSeparate" => BlendCommand::Factors {
            src_rgb: n(cx, 2)? as u32,
            dst_rgb: n(cx, 3)? as u32,
            src_alpha: n(cx, 4)? as u32,
            dst_alpha: n(cx, 5)? as u32,
        },
        "blendEquation" => {
            let mode = n(cx, 2)? as u32;
            BlendCommand::Equation {
                rgb: mode,
                alpha: mode,
            }
        },
        "blendEquationSeparate" => BlendCommand::Equation {
            rgb: n(cx, 2)? as u32,
            alpha: n(cx, 3)? as u32,
        },
        "blendColor" => BlendCommand::Color([
            n(cx, 2)? as f32,
            n(cx, 3)? as f32,
            n(cx, 4)? as f32,
            n(cx, 5)? as f32,
        ]),
        _ => unreachable!("blend command routing"),
    }))
}
