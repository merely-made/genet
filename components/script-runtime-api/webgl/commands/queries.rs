// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::QueryCommand;

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    Ok(Command::Query(match name {
        "createQuery" => QueryCommand::Create,
        "beginQuery" => QueryCommand::Begin {
            target: number::<E>(cx, 2)? as u32,
            query: object::<E>(cx, 3)?,
        },
        "endQuery" => QueryCommand::End {
            target: number::<E>(cx, 2)? as u32,
        },
        "getQuery" => QueryCommand::Current {
            target: number::<E>(cx, 2)? as u32,
            pname: number::<E>(cx, 3)? as u32,
        },
        "getQueryParameter" => QueryCommand::Parameter {
            query: object::<E>(cx, 2)?,
            pname: number::<E>(cx, 3)? as u32,
        },
        _ => return Err(cx.error("invalid WebGL query command")),
    }))
}
