// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{ClearBufferValue, ColorBufferCommand, PixelArrayKind, ReadDestination};

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    let n = |cx: &mut E::CallCx<'_>, index| number::<E>(cx, index);
    let command = match name {
        "readPixels" => {
            return Ok(Command::ReadPixels {
                x: n(cx, 2)? as i32,
                y: n(cx, 3)? as i32,
                width: n(cx, 4)? as i32,
                height: n(cx, 5)? as i32,
                format: n(cx, 6)? as u32,
                ty: n(cx, 7)? as u32,
                destination: match n(cx, 9)? as u32 {
                    0 => ReadDestination::Null,
                    1 => ReadDestination::Bytes(n(cx, 8)? as u64),
                    3 => ReadDestination::PackBuffer(n(cx, 8)? as i64),
                    4 => ReadDestination::TypedArray {
                        kind: PixelArrayKind::SignedInt,
                        size: n(cx, 8)? as u64,
                    },
                    5 => ReadDestination::TypedArray {
                        kind: PixelArrayKind::UnsignedInt,
                        size: n(cx, 8)? as u64,
                    },
                    6 => ReadDestination::TypedArray {
                        kind: PixelArrayKind::Float32,
                        size: n(cx, 8)? as u64,
                    },
                    _ => ReadDestination::OtherView,
                },
            });
        },
        "drawBuffers" => {
            ColorBufferCommand::DrawBuffers(typed_words::<E, u32>(cx, 2, u32::from_ne_bytes)?)
        },
        "readBuffer" => ColorBufferCommand::ReadBuffer(n(cx, 2)? as u32),
        "invalidateFramebuffer" | "invalidateSubFramebuffer" => ColorBufferCommand::InvalidateFramebuffer {
            target: n(cx, 2)? as u32,
            attachments: typed_words::<E, u32>(cx, 3, u32::from_ne_bytes)?,
            rect: if name == "invalidateSubFramebuffer" {
                Some([n(cx, 4)? as i32, n(cx, 5)? as i32, n(cx, 6)? as i32, n(cx, 7)? as i32])
            } else {
                None
            },
        },
        "blitFramebuffer" => ColorBufferCommand::BlitFramebuffer {
            source: [n(cx, 2)? as i32, n(cx, 3)? as i32, n(cx, 4)? as i32, n(cx, 5)? as i32],
            destination: [n(cx, 6)? as i32, n(cx, 7)? as i32, n(cx, 8)? as i32, n(cx, 9)? as i32],
            mask: n(cx, 10)? as u32,
            filter: n(cx, 11)? as u32,
        },
        _ => ColorBufferCommand::ClearBuffer {
            buffer: n(cx, 2)? as u32,
            draw_buffer: n(cx, 3)? as i32,
            value: match name {
                "clearBufferfv" => ClearBufferValue::Float(list::<E, f32>(cx, f32::from_ne_bytes)?),
                "clearBufferiv" => {
                    ClearBufferValue::Signed(list::<E, i32>(cx, i32::from_ne_bytes)?)
                },
                "clearBufferuiv" => {
                    ClearBufferValue::Unsigned(list::<E, u32>(cx, u32::from_ne_bytes)?)
                },
                "clearBufferfi" => ClearBufferValue::DepthStencil {
                    depth: n(cx, 4)? as f32,
                    stencil: n(cx, 5)? as i32,
                },
                _ => unreachable!("color buffer command routing"),
            },
        },
    };
    Ok(Command::ColorBuffers(command))
}

fn list<E: ScriptEngine, T>(
    cx: &mut E::CallCx<'_>,
    from_word: fn([u8; 4]) -> T,
) -> Result<UniformList<T>, E::Error> {
    let values = typed_words::<E, T>(cx, 4, from_word)?;
    uniform_list::<E, T>(cx, values, 5)
}
