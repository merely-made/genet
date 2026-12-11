// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_api::UniformBlockCommand;

use super::{CallCx, Command, ScriptEngine, number, object, string};

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    use UniformBlockCommand::*;
    let program = object::<E>(cx, 2)?;
    let command = match name {
        "getUniformIndices" => {
            let names = serde_json::from_str(&string::<E>(cx, 3)?)
                .map_err(|_| cx.error("invalid uniform name list"))?;
            Indices { program, names }
        },
        "getActiveUniforms" => {
            let indices = serde_json::from_str(&string::<E>(cx, 3)?)
                .map_err(|_| cx.error("invalid uniform index list"))?;
            Uniforms {
                program,
                indices,
                pname: number::<E>(cx, 4)? as u32,
            }
        },
        "getUniformBlockIndex" => Index {
            program,
            name: string::<E>(cx, 3)?,
        },
        "getActiveUniformBlockParameter" => Parameter {
            program,
            index: number::<E>(cx, 3)? as u32,
            pname: number::<E>(cx, 4)? as u32,
        },
        "getActiveUniformBlockName" => Name {
            program,
            index: number::<E>(cx, 3)? as u32,
        },
        "uniformBlockBinding" => Binding {
            program,
            index: number::<E>(cx, 3)? as u32,
            binding: number::<E>(cx, 4)? as u32,
        },
        _ => unreachable!("only uniform blocks use this decoder"),
    };
    Ok(Command::UniformBlock(command))
}
