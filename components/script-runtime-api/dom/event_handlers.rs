// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! `__ehTake()`: drain the arena's queued `on*` content attribute changes.
//! The bootstrap compiles and registers handlers; the arena only records
//! which element's attribute changed, parser-set attributes included.

use super::*;

/// One change per line, `<node raw id>\t<local name>\t<1 present, 0 removed>`.
/// Empty when none.
pub(crate) struct Take;
impl<E: ScriptEngine> NativeFn<E> for Take {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let encoded = with_dom::<E, _>(cx, |dom| {
            if !dom.has_handler_attribute_changes() {
                return String::new();
            }
            let mut out = String::new();
            for change in dom.take_handler_attribute_changes() {
                if !dom.is_live(change.element) {
                    continue;
                }
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!(
                    "{}\t{}\t{}",
                    change.element.raw(),
                    change.local,
                    u8::from(change.present)
                ));
            }
            out
        })
        .unwrap_or_default();
        cx.make_string(&encoded)
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Take>("__ehTake", 0)?;
    Ok(())
}
