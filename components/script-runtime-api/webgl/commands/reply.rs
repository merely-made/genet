// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_api::{PowerPreference, Reply, UniformValue};

use super::{CallCx, ScriptEngine};

pub(super) fn encode_parameter<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    reply: Reply,
) -> Result<E::Value, E::Error> {
    let parameter = match reply {
        Reply::Int(value) => format!("i{value}"),
        Reply::Float(value) => format!("F{}", value.to_bits()),
        Reply::Float2([first, second]) => format!("f{},{}", first.to_bits(), second.to_bits()),
        Reply::Bool(value) => if value { "b1" } else { "b0" }.to_owned(),
        Reply::Text(value) => format!("s{value}"),
        Reply::UIntList(values) => format!("u{}", serde_json::json!(values)),
        Reply::Uniform(UniformValue::Int(values)) => format!("I{}", serde_json::json!(values)),
        Reply::Object(id) => format!("o{}", id.0),
        Reply::Float4(values) => format!(
            "f{},{},{},{}",
            values[0].to_bits(),
            values[1].to_bits(),
            values[2].to_bits(),
            values[3].to_bits()
        ),
        _ => return Ok(cx.make_null()),
    };
    cx.make_string(&parameter)
}

pub(super) fn encode<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    reply: Reply,
    canvas_snapshot: bool,
) -> Result<E::Value, E::Error> {
    if let (true, Reply::Bytes(bytes)) = (canvas_snapshot, &reply) {
        let target = cx.arg(2);
        if cx.write_byte_array(&target, bytes).is_ok() {
            return cx.make_string(&format!("#{}", bytes.len()));
        }
    }
    // Dense rows can go straight into the branded JS byte view. Keep the
    // row protocol for clipped/strided writes and engines without a native
    // view operation: unrelated destination bytes must not be rewritten.
    if let Reply::PixelRows {
        x: 0,
        y: 0,
        row_bytes,
        destination_stride,
        bytes,
    } = &reply
    {
        if u64::from(*row_bytes) == *destination_stride {
            let target = cx.arg(10);
            if cx.write_byte_array(&target, bytes).is_ok() {
                return Ok(cx.undefined());
            }
        }
    }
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
        Reply::ShaderPrecisionFormat {
            range_min,
            range_max,
            precision,
        } => serde_json::json!([range_min, range_max, precision]).to_string(),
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
