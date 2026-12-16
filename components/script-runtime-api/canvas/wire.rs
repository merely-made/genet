// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Image and ImageData records on the worker wire: staged as binary
//! attachments when sent, taken from the arrived message's held list when
//! deserialized (plan R6). Same-agent clones keep their inline records.

use crate::SharedHost;
use crate::attachments::Attachment;
use script_engine_api::CallCx;
use std::sync::Arc;

pub(super) const BEGIN: u32 = 5;
pub(super) const STAGE_IMAGE: u32 = 6;
pub(super) const STAGE_BYTES: u32 = 7;
pub(super) const TAKE_IMAGE: u32 = 8;
pub(super) const TAKE_BYTES: u32 = 9;

fn index<C: CallCx + ?Sized>(cx: &mut C, at: usize) -> Result<Option<u32>, C::Error> {
    let value = cx.arg(at);
    let n = cx.value_to_number(&value)?;
    Ok((n.is_finite() && n >= 0.0 && n <= f64::from(u32::MAX)).then_some(n as u32))
}

fn answer<C: CallCx + ?Sized>(cx: &mut C, value: Option<usize>) -> Result<C::Value, C::Error> {
    match value {
        Some(value) => cx.make_string(&value.to_string()),
        None => Ok(cx.make_null()),
    }
}

/// `op` is one of the constants above; arguments follow it.
pub(super) fn call<C: CallCx + ?Sized>(
    cx: &mut C,
    host: &SharedHost,
    op: u32,
) -> Result<C::Value, C::Error> {
    match op {
        BEGIN => {
            host.borrow_mut().attachments.begin();
            Ok(cx.undefined())
        },
        // (op, imageId, optional straight RGBA mode) -> attachment index
        STAGE_IMAGE => {
            let id = index(cx, 1)?;
            let straight = index(cx, 2)? == Some(2);
            let mut h = host.borrow_mut();
            let attachment = id.and_then(|id| {
                if straight {
                    h.canvas.straight_rgba8(id).map(Attachment::Bytes)
                } else {
                    h.canvas.image(id).map(Attachment::Image)
                }
            });
            let staged = attachment.and_then(|attachment| h.attachments.stage(attachment));
            drop(h);
            answer(cx, staged)
        },
        // (op, bytes) -> attachment index
        STAGE_BYTES => {
            let bytes = {
                let value = cx.arg(1);
                cx.copy_byte_array(&value)?
            };
            let staged = host
                .borrow_mut()
                .attachments
                .stage(Attachment::Bytes(bytes.into()));
            answer(cx, staged)
        },
        // (op, token, index) -> a new image id in this realm's registry
        TAKE_IMAGE => {
            let (token, at) = (index(cx, 1)?, index(cx, 2)?);
            let mut h = host.borrow_mut();
            let image =
                token
                    .zip(at)
                    .and_then(|(token, at)| match h.attachments.get(token, at as usize) {
                        Some(Attachment::Image(image)) => Some(Arc::clone(image)),
                        _ => None,
                    });
            let id = image.map(|image| h.canvas.add_image(image) as usize);
            drop(h);
            answer(cx, id)
        },
        // (op, token, index, target) -> writes the bytes into `target`
        TAKE_BYTES => {
            let (token, at) = (index(cx, 1)?, index(cx, 2)?);
            let bytes = token.zip(at).and_then(|(token, at)| {
                match host.borrow().attachments.get(token, at as usize) {
                    Some(Attachment::Bytes(bytes)) => Some(Arc::clone(bytes)),
                    _ => None,
                }
            });
            let Some(bytes) = bytes else {
                return Ok(cx.make_null());
            };
            let target = cx.arg(3);
            cx.write_byte_array(&target, &bytes)?;
            answer(cx, Some(bytes.len()))
        },
        _ => Err(cx.error("unknown canvas image operation")),
    }
}
