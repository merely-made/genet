// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    use Command::*;
    macro_rules! n {
        ($slot:literal, $kind:ty) => {
            number::<E>(cx, $slot)? as $kind
        };
    }
    let command = match name {
        "clearStencil" => ClearStencil(n!(2, i32)),
        "stencilMask" => StencilMask(n!(2, u32)),
        "stencilMaskSeparate" => StencilMaskSeparate {
            face: n!(2, u32),
            mask: n!(3, u32),
        },
        "stencilFunc" => StencilFunc {
            func: n!(2, u32),
            reference: n!(3, i32),
            mask: n!(4, u32),
        },
        "stencilFuncSeparate" => StencilFuncSeparate {
            face: n!(2, u32),
            func: n!(3, u32),
            reference: n!(4, i32),
            mask: n!(5, u32),
        },
        "stencilOp" => StencilOp {
            fail: n!(2, u32),
            depth_fail: n!(3, u32),
            pass: n!(4, u32),
        },
        "stencilOpSeparate" => StencilOpSeparate {
            face: n!(2, u32),
            fail: n!(3, u32),
            depth_fail: n!(4, u32),
            pass: n!(5, u32),
        },
        _ => return Err(cx.error("invalid WebGL command")),
    };
    Ok(command)
}
