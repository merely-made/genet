// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_api::TransformFeedbackCommand;

use super::{CallCx, Command, ScriptEngine, number, object, string};

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    use TransformFeedbackCommand::*;
    let command = match name {
        "createTransformFeedback" => Create,
        "bindTransformFeedback" => Bind {
            target: number::<E>(cx, 2)? as u32,
            object: object::<E>(cx, 3)?,
        },
        "transformFeedbackVaryings" => {
            let source = string::<E>(cx, 3)?;
            let names = serde_json::from_str(&source)
                .map_err(|_| cx.error("invalid transform feedback varying list"))?;
            Varyings {
                program: object::<E>(cx, 2)?,
                names,
                mode: number::<E>(cx, 4)? as u32,
            }
        },
        "getTransformFeedbackVarying" => Varying {
            program: object::<E>(cx, 2)?,
            index: number::<E>(cx, 3)? as u32,
        },
        "bindBufferBase" | "bindBufferRange" => BindBuffer {
            target: number::<E>(cx, 2)? as u32,
            index: number::<E>(cx, 3)? as u32,
            buffer: object::<E>(cx, 4)?,
            range: if name == "bindBufferRange" {
                Some((number::<E>(cx, 5)? as i64, number::<E>(cx, 6)? as i64))
            } else {
                None
            },
        },
        "getIndexedParameter" => IndexedParameter {
            name: number::<E>(cx, 2)? as u32,
            index: number::<E>(cx, 3)? as u32,
        },
        "beginTransformFeedback" => Begin(number::<E>(cx, 2)? as u32),
        "endTransformFeedback" => End,
        "pauseTransformFeedback" => Pause,
        "resumeTransformFeedback" => Resume,
        "getBufferSubData" => {
            return Ok(Command::GetBufferSubData {
                target: number::<E>(cx, 2)? as u32,
                offset: number::<E>(cx, 3)? as i64,
                size: number::<E>(cx, 4)? as u64,
            });
        },
        "copyBufferSubData" => {
            return Ok(Command::CopyBufferSubData {
                read_target: number::<E>(cx, 2)? as u32,
                write_target: number::<E>(cx, 3)? as u32,
                read_offset: number::<E>(cx, 4)? as i64,
                write_offset: number::<E>(cx, 5)? as i64,
                size: number::<E>(cx, 6)? as i64,
            });
        },
        "drawArraysInstanced" => {
            return Ok(Command::DrawArraysInstanced {
                mode: number::<E>(cx, 2)? as u32,
                first: number::<E>(cx, 3)? as i32,
                count: number::<E>(cx, 4)? as i32,
                instances: number::<E>(cx, 5)? as i32,
            });
        },
        _ => unreachable!("only this family uses the transform feedback decoder"),
    };
    Ok(Command::TransformFeedback(command))
}
