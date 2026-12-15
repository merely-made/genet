// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{CallCx, NativeFn, ScriptEngine};

/// Registration can call a method borrowed from a third realm. Neither that
/// method nor the event target determines a callback function's global.
pub(super) struct ListenerRealm;

impl<E: ScriptEngine> NativeFn<E> for ListenerRealm {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let callback = cx.arg(0);
        match cx.function_realm(&callback) {
            Some(realm) => cx.make_string(&realm.to_string()),
            None => Ok(cx.undefined()),
        }
    }
}
