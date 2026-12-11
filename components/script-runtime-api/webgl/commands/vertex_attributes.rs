// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{Command, ScriptEngine, number, typed_words};
use webgl_api::VertexAttribIntegerCommand;

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    let index = number::<E>(cx, 2)? as u32;
    Ok(Command::VertexAttribInteger(
        if name == "vertexAttribIPointer" {
            VertexAttribIntegerCommand::Pointer {
                index,
                size: number::<E>(cx, 3)? as i32,
                ty: number::<E>(cx, 4)? as u32,
                stride: number::<E>(cx, 5)? as i32,
                offset: number::<E>(cx, 6)? as i64,
            }
        } else {
            VertexAttribIntegerCommand::Value {
                index,
                signed: number::<E>(cx, 3)? != 0.0,
                words: typed_words::<E, _>(cx, 4, u32::from_ne_bytes)?,
            }
        },
    ))
}
