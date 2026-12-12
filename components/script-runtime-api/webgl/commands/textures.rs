// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{PixelArrayKind, PixelSource, SamplerCommand};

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
    Ok(match name {
        "createTexture" => CreateTexture,
        "bindTexture" => BindTexture {
            target: n!(2, u32),
            texture: object::<E>(cx, 3)?,
        },
        "activeTexture" => ActiveTexture(n!(2, u32)),
        "createSampler" => Sampler(SamplerCommand::Create),
        "bindSampler" => Sampler(SamplerCommand::Bind {
            unit: n!(2, u32),
            sampler: object::<E>(cx, 3)?,
        }),
        "getSamplerParameter" => Sampler(SamplerCommand::Parameter {
            sampler: object::<E>(cx, 2)?,
            pname: n!(3, u32),
        }),
        "setSamplerParameter" => Sampler(SamplerCommand::SetParameter {
            sampler: object::<E>(cx, 2)?,
            pname: n!(3, u32),
            value: number::<E>(cx, 4)?,
        }),
        "texImage2D" => TexImage2D {
            target: n!(2, u32),
            level: n!(3, i32),
            internal_format: n!(4, u32),
            width: n!(5, i32),
            height: n!(6, i32),
            border: n!(7, i32),
            format: n!(8, u32),
            ty: n!(9, u32),
            pixels: source::<E>(cx, 10)?,
        },
        "texSubImage2D" => TexSubImage2D {
            target: n!(2, u32),
            level: n!(3, i32),
            x_offset: n!(4, i32),
            y_offset: n!(5, i32),
            width: n!(6, i32),
            height: n!(7, i32),
            format: n!(8, u32),
            ty: n!(9, u32),
            pixels: source::<E>(cx, 10)?,
        },
        "texStorage2D" => TexStorage2D {
            target: n!(2, u32),
            levels: n!(3, i32),
            internal_format: n!(4, u32),
            width: n!(5, i32),
            height: n!(6, i32),
        },
        "getTexParameter" => GetTexParameter {
            target: n!(2, u32),
            pname: n!(3, u32),
        },
        "setTexParameter" => SetTexParameter {
            target: n!(2, u32),
            pname: n!(3, u32),
            value: number::<E>(cx, 4)?,
        },
        "copyTexImage2D" => CopyTexImage2D {
            target: n!(2, u32),
            level: n!(3, i32),
            internal_format: n!(4, u32),
            x: n!(5, i32),
            y: n!(6, i32),
            width: n!(7, i32),
            height: n!(8, i32),
            border: n!(9, i32),
        },
        "copyTexSubImage2D" => CopyTexSubImage2D {
            target: n!(2, u32),
            level: n!(3, i32),
            x_offset: n!(4, i32),
            y_offset: n!(5, i32),
            x: n!(6, i32),
            y: n!(7, i32),
            width: n!(8, i32),
            height: n!(9, i32),
        },
        "texImage3D" => TexImage3D {
            target: n!(2, u32),
            level: n!(3, i32),
            internal_format: n!(4, u32),
            width: n!(5, i32),
            height: n!(6, i32),
            depth: n!(7, i32),
            border: n!(8, i32),
            format: n!(9, u32),
            ty: n!(10, u32),
            pixels: source::<E>(cx, 11)?,
        },
        "texSubImage3D" => TexSubImage3D {
            target: n!(2, u32),
            level: n!(3, i32),
            x_offset: n!(4, i32),
            y_offset: n!(5, i32),
            z_offset: n!(6, i32),
            width: n!(7, i32),
            height: n!(8, i32),
            depth: n!(9, i32),
            format: n!(10, u32),
            ty: n!(11, u32),
            pixels: source::<E>(cx, 12)?,
        },
        "texStorage3D" => TexStorage3D {
            target: n!(2, u32),
            levels: n!(3, i32),
            internal_format: n!(4, u32),
            width: n!(5, i32),
            height: n!(6, i32),
            depth: n!(7, i32),
        },
        "copyTexSubImage3D" => CopyTexSubImage3D {
            target: n!(2, u32),
            level: n!(3, i32),
            x_offset: n!(4, i32),
            y_offset: n!(5, i32),
            z_offset: n!(6, i32),
            x: n!(7, i32),
            y: n!(8, i32),
            width: n!(9, i32),
            height: n!(10, i32),
        },
        _ => return Err(cx.error("invalid WebGL texture command")),
    })
}

fn source<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    at: usize,
) -> Result<Option<PixelSource>, E::Error> {
    let code = number::<E>(cx, at + 1)? as u32;
    if code == 0 {
        return Ok(None);
    }
    let mut kind = match code {
        1 => PixelArrayKind::Byte,
        2 => PixelArrayKind::UnsignedShort,
        4 => PixelArrayKind::SignedByte,
        5 => PixelArrayKind::SignedShort,
        6 => PixelArrayKind::UnsignedInt,
        7 => PixelArrayKind::SignedInt,
        8 => PixelArrayKind::Float32,
        9 | 10 => {
            let flags = number::<E>(cx, at + 4)? as u32;
            PixelArrayKind::DomRgba8 {
                width: number::<E>(cx, at + 2)? as u32,
                height: number::<E>(cx, at + 3)? as u32,
                premultiplied: flags & 1 != 0,
                apply_unpack_transform: flags & 2 != 0,
            }
        },
        11 => PixelArrayKind::UnavailableDom,
        13 => PixelArrayKind::LostWebGlCanvas,
        12 => PixelArrayKind::UnpackBuffer {
            offset: number::<E>(cx, at)? as i64,
        },
        _ => PixelArrayKind::Other,
    };
    let bytes = match code {
        10 => {
            let id = number::<E>(cx, at)? as u32;
            let straight = number::<E>(cx, at + 4)? as u32 & 4 != 0;
            let pixels = cx.host_data().and_then(|data| {
                let host = data.downcast_ref::<RefCell<HostState>>()?;
                host.borrow().canvas.image_rgba8(id, straight)
            });
            if let Some(bytes) = pixels {
                bytes
            } else {
                kind = PixelArrayKind::UnavailableDom;
                Vec::new()
            }
        },
        11..=13 => Vec::new(),
        _ => {
            let value = cx.arg(at);
            cx.copy_uint8_array(&value)?
        },
    };
    let src_offset = if code <= 8 {
        number::<E>(cx, at + 2)?.trunc().rem_euclid(2.0f64.powi(64)) as u64
    } else {
        0
    };
    Ok(Some(PixelSource {
        kind,
        bytes,
        src_offset,
    }))
}
