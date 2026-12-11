// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{BlockSource, ClientBytes, CompressedTextureCommand};

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    macro_rules! n {
        ($at:literal, $ty:ty) => {
            number::<E>(cx, $at)? as $ty
        };
    }
    if name == "bufferSubData" {
        return Ok(Command::BufferSubData {
            target: n!(2, u32),
            offset: n!(3, i64),
            source: client::<E>(cx, 4)?,
        });
    }
    Ok(Command::CompressedTexture(match name {
        "compressedTextureImage" => CompressedTextureCommand::Image {
            target: n!(2, u32),
            level: n!(3, i32),
            format: n!(4, u32),
            size: [n!(5, i32), n!(6, i32), n!(7, i32)],
            border: n!(8, i32),
            layered: n!(9, u32) != 0,
            source: source::<E>(cx, 10)?,
        },
        "compressedTextureSubImage" => CompressedTextureCommand::SubImage {
            target: n!(2, u32),
            level: n!(3, i32),
            format: n!(4, u32),
            offset: [n!(5, i32), n!(6, i32), n!(7, i32)],
            size: [n!(8, i32), n!(9, i32), n!(10, i32)],
            layered: n!(11, u32) != 0,
            source: source::<E>(cx, 12)?,
        },
        _ => return Err(cx.error("unknown compressed texture command")),
    }))
}

fn source<E: ScriptEngine>(cx: &mut E::CallCx<'_>, at: usize) -> Result<BlockSource, E::Error> {
    if number::<E>(cx, at)? == 1.0 {
        Ok(BlockSource::Buffer {
            byte_length: number::<E>(cx, at + 1)? as i32,
            offset: number::<E>(cx, at + 2)? as i64,
        })
    } else {
        Ok(BlockSource::Client(client::<E>(cx, at + 1)?))
    }
}

fn client<E: ScriptEngine>(cx: &mut E::CallCx<'_>, at: usize) -> Result<ClientBytes, E::Error> {
    let view = cx.arg(at);
    Ok(ClientBytes {
        bytes: cx.copy_uint8_array(&view)?,
        element_bytes: number::<E>(cx, at + 1)? as u8,
        element_offset: number::<E>(cx, at + 2)?.trunc().rem_euclid(2.0f64.powi(64)) as u64,
        element_length: number::<E>(cx, at + 3)? as u32,
    })
}
