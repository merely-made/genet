// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_api::{PowerPreference, Reply, UniformValue};

use super::{CallCx, ScriptEngine};

pub(super) fn encode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    reply: Reply,
) -> Result<E::Value, E::Error> {
    let text = match reply {
        Reply::None => return Ok(cx.undefined()),
        Reply::Null => return Ok(cx.make_null()),
        Reply::Bool(value) => if value { "1" } else { "0" }.to_owned(),
        Reply::Int(value) => value.to_string(),
        Reply::Float(value) => value.to_string(),
        Reply::Float2(_) | Reply::Float4(_) | Reply::UIntList(_) => {
            unreachable!("numeric query returns a tagged parameter")
        },
        Reply::Text(value) => value,
        Reply::Extensions(names) => serde_json::json!(names).to_string(),
        Reply::Extension { name, constants } => serde_json::json!([name, constants]).to_string(),
        Reply::Bytes(bytes) => bytes.into_iter().map(char::from).collect(),
        Reply::Object(value) => value.0.to_string(),
        Reply::ObjectList(ids) => serde_json::json!(
            ids.into_iter()
                .map(|id| id.0.to_string())
                .collect::<Vec<_>>()
        )
        .to_string(),
        Reply::Uniform(value) => match value {
            UniformValue::Float(values) => {
                let bits: Vec<u32> = values.into_iter().map(f32::to_bits).collect();
                serde_json::json!(["f", bits]).to_string()
            },
            UniformValue::Int(values) => serde_json::json!(["i", values]).to_string(),
            UniformValue::UInt(values) => serde_json::json!(["u", values]).to_string(),
            UniformValue::Bool(values) => serde_json::json!(["b", values]).to_string(),
        },
        Reply::ActiveInfo { name, size, ty } => serde_json::json!([name, size, ty]).to_string(),
        Reply::Attributes(value) => {
            let power = match value.power_preference {
                PowerPreference::Default => "default",
                PowerPreference::LowPower => "low-power",
                PowerPreference::HighPerformance => "high-performance",
            };
            let flags = [
                value.alpha,
                value.depth,
                value.stencil,
                value.antialias,
                value.premultiplied_alpha,
                value.preserve_drawing_buffer,
                value.fail_if_major_performance_caveat,
                value.desynchronized,
            ]
            .into_iter()
            .map(|v| if v { '1' } else { '0' })
            .collect::<String>();
            format!("{flags},{power}")
        },
        Reply::DrawingBuffer {
            width,
            height,
            external_texture_key,
        } => {
            let key = external_texture_key
                .map(|key| key.to_string())
                .unwrap_or_default();
            format!("{width},{height},{key}")
        },
        Reply::PixelRows {
            x,
            y,
            row_bytes,
            destination_stride,
            bytes,
        } => {
            let mut text = format!("{x},{y},{row_bytes},{destination_stride};");
            text.extend(bytes.into_iter().map(char::from));
            text
        },
    };
    cx.make_string(&text)
}
