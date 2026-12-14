// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! File API reading: the runtime owns the read task and the immutable Blob
//! slots. Encode the snapshot here rather than looping over bytes in script.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use encoding_rs::{Encoding, UTF_8};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

struct Package;

impl<E: ScriptEngine> NativeFn<E> for Package {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let data = cx.arg(0);
        let bytes = cx.copy_byte_array(&data)?;
        let mode = cx.arg(1);
        let mode = cx.value_to_string(&mode)?;
        let result = match mode.as_str() {
            "text" => {
                let encoding = cx.arg(2);
                let label = cx.value_to_string(&encoding)?;
                let charset = cx.arg(3);
                let charset = cx.value_to_string(&charset)?;
                // File API "package data": explicit label, then the blob's
                // MIME charset, then UTF-8. A BOM overrides all three.
                let fallback = Encoding::for_label(label.as_bytes())
                    .or_else(|| Encoding::for_label(charset.as_bytes()))
                    .unwrap_or(UTF_8);
                return cx.make_string(&fallback.decode(&bytes).0);
            },
            "binary" => bytes.into_iter().map(char::from).collect::<String>(),
            "data" => STANDARD.encode(bytes),
            _ => return Err(cx.error("Unknown FileReader result type")),
        };
        cx.make_string(&result)
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.eval("Object.defineProperty(globalThis, '__fileReaderPackage', { configurable: true, writable: true });")?;
    engine.set_function::<Package>("__fileReaderPackage", 4)?;
    engine.eval(include_str!("file_reader.js")).map(|_| ())
}

#[cfg(test)]
#[path = "file_reader/tests.rs"]
mod tests;
