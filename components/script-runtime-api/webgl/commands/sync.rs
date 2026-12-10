// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{Command, ScriptEngine, number, object};

pub(super) fn decode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    name: &str,
) -> Result<Command, E::Error> {
    Ok(match name {
        "fenceSync" => Command::FenceSync {
            condition: number::<E>(cx, 2)? as u32,
            flags: number::<E>(cx, 3)? as u32,
        },
        "clientWaitSync" => Command::ClientWaitSync {
            sync: object::<E>(cx, 2)?,
            flags: number::<E>(cx, 3)? as u32,
            timeout: timeout_bits(number::<E>(cx, 4)?),
        },
        "waitSync" => Command::WaitSync {
            sync: object::<E>(cx, 2)?,
            flags: number::<E>(cx, 3)? as u32,
            timeout: timeout_bits(number::<E>(cx, 4)?) as i64,
        },
        "getSyncParameter" => Command::GetSyncParameter {
            sync: object::<E>(cx, 2)?,
            pname: number::<E>(cx, 3)? as u32,
        },
        _ => unreachable!("only sync commands use the sync decoder"),
    })
}

fn timeout_bits(number: f64) -> u64 {
    let remainder = number.trunc() % 2.0_f64.powi(64);
    if remainder < 0.0 {
        // Adding 2^64 in floating point can round away the remainder.
        0_u64.wrapping_sub((-remainder) as u64)
    } else {
        remainder as u64
    }
}
