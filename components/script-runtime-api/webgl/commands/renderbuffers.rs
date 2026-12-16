// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_api::RenderbufferCommand;

use super::*;

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    use RenderbufferCommand::*;
    let target = |cx: &mut E::CallCx<'_>, at| number::<E>(cx, at).map(|value| value as u32);
    let command = match name {
        "createRenderbuffer" => Create,
        "bindRenderbuffer" => Bind {
            target: target(cx, 2)?,
            renderbuffer: object::<E>(cx, 3)?,
        },
        "renderbufferStorage" => Storage {
            target: target(cx, 2)?,
            internal_format: target(cx, 3)?,
            width: number::<E>(cx, 4)? as i32,
            height: number::<E>(cx, 5)? as i32,
        },
        "renderbufferStorageMultisample" => StorageMultisample {
            target: target(cx, 2)?,
            samples: number::<E>(cx, 3)? as i32,
            internal_format: target(cx, 4)?,
            width: number::<E>(cx, 5)? as i32,
            height: number::<E>(cx, 6)? as i32,
        },
        "getInternalformatParameter" => InternalformatParameter {
            target: target(cx, 2)?,
            internal_format: target(cx, 3)?,
            pname: target(cx, 4)?,
        },
        "getRenderbufferParameter" => Parameter {
            target: target(cx, 2)?,
            pname: target(cx, 3)?,
        },
        "framebufferRenderbuffer" => Attach {
            target: target(cx, 2)?,
            attachment: target(cx, 3)?,
            renderbuffer_target: target(cx, 4)?,
            renderbuffer: object::<E>(cx, 5)?,
        },
        "getFramebufferAttachmentParameter" => AttachmentParameter {
            target: target(cx, 2)?,
            attachment: target(cx, 3)?,
            pname: target(cx, 4)?,
        },
        _ => unreachable!("only renderbuffer commands enter this path"),
    };
    Ok(Command::Renderbuffer(command))
}
