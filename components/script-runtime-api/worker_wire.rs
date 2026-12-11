// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Worker helper framing, protocol 6 (plan R6). A frame is a big-endian
//! `u32` length, then a kind byte and its body:
//!
//! - `JSON`: the message as JSON.
//! - `ATTACHED`: `u32` JSON length, the JSON, `u32` count, then each
//!   attachment: a tag byte, for an image `u32` width and `u32` height, then
//!   `u32` length and the bytes (premultiplied RGBA8 for an image).
//! - `CANVAS`: a committed placeholder frame: `u64` placeholder, `u32` width,
//!   `u32` height, `u64` generation, a `u8` origin-clean flag, `u32` length,
//!   premultiplied RGBA8.
//!
//! The JSON part keeps the configured frame cap; binary sections have their
//! own bounds, so pixels never count against it or pass through base64.

use std::io::{self, Read, Write};
use std::sync::Arc;

use genet_canvas2d::CanvasFrame;
use netrender::vello_backends::surface::premultiplied_pixmap;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::attachments::{Attachment, Attachments, MAX_ATTACHMENTS};
use crate::canvas::MAX_PIXELS;
use crate::worker::{FromWorker, ToWorker};

const JSON: u8 = 0;
const ATTACHED: u8 = 1;
const CANVAS: u8 = 2;

const TAG_IMAGE: u8 = 0;
const TAG_BYTES: u8 = 1;

/// Largest single binary section: one maximal canvas bitmap.
const MAX_SECTION: usize = (MAX_PIXELS * 4) as usize;
pub(crate) const MAX_WEBGL_PACKET_BYTES: usize = MAX_SECTION;
/// Largest binary total in one frame.
const MAX_BINARY: usize = 256 * 1024 * 1024;

/// What one frame carried.
pub(crate) enum Frame<T> {
    Message(T),
    Canvas(u64, CanvasFrame),
}

/// Messages whose attachments travel in the frame's binary section.
pub(crate) trait Attached {
    fn take_attachments(&mut self) -> Attachments;
    fn put_attachments(&mut self, attachments: Attachments);
}

impl Attached for ToWorker {
    fn take_attachments(&mut self) -> Attachments {
        match self {
            Self::Message(_, a) | Self::PortMessage(_, _, a) | Self::WebGl(_, a) => std::mem::take(a),
            _ => Attachments::default(),
        }
    }
    fn put_attachments(&mut self, attachments: Attachments) {
        if let Self::Message(_, a) | Self::PortMessage(_, _, a) | Self::WebGl(_, a) = self {
            *a = attachments;
        }
    }
}

impl Attached for FromWorker {
    fn take_attachments(&mut self) -> Attachments {
        match self {
            Self::Message(_, a) | Self::PortMessage(_, _, a) | Self::WebGl(_, a) => std::mem::take(a),
            _ => Attachments::default(),
        }
    }
    fn put_attachments(&mut self, attachments: Attachments) {
        if let Self::Message(_, a) | Self::PortMessage(_, _, a) | Self::WebGl(_, a) = self {
            *a = attachments;
        }
    }
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

fn json<T: Serialize>(value: &T, max: usize) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    if bytes.len() > max {
        return Err(invalid("worker frame too large"));
    }
    Ok(bytes)
}

fn emit(out: &mut impl Write, kind: u8, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len() + 1).map_err(|_| invalid("worker frame too large"))?;
    out.write_all(&len.to_be_bytes())?;
    out.write_all(&[kind])?;
    out.write_all(body)?;
    out.flush()
}

fn put_u32(body: &mut Vec<u8>, value: usize) -> io::Result<()> {
    let value = u32::try_from(value).map_err(|_| invalid("worker frame section too large"))?;
    body.extend_from_slice(&value.to_be_bytes());
    Ok(())
}

/// Write a plain JSON frame (the hello exchange).
pub(crate) fn write_json<T: Serialize>(
    out: &mut impl Write,
    value: &T,
    max: usize,
) -> io::Result<()> {
    emit(out, JSON, &json(value, max)?)
}

/// Write a message, with its attachments when it has any.
pub(crate) fn write_message<T: Serialize + Attached>(
    out: &mut impl Write,
    mut value: T,
    max: usize,
) -> io::Result<()> {
    let attachments = value.take_attachments();
    let text = json(&value, max)?;
    if attachments.is_empty() {
        return emit(out, JSON, &text);
    }
    let mut body = Vec::with_capacity(text.len() + 8);
    put_u32(&mut body, text.len())?;
    body.extend_from_slice(&text);
    put_u32(&mut body, attachments.0.len())?;
    for attachment in &attachments.0 {
        match attachment {
            Attachment::Image(image) => {
                body.push(TAG_IMAGE);
                put_u32(&mut body, usize::from(image.width()))?;
                put_u32(&mut body, usize::from(image.height()))?;
                let data = image.data_as_u8_slice();
                put_u32(&mut body, data.len())?;
                body.extend_from_slice(data);
            },
            Attachment::Bytes(bytes) => {
                body.push(TAG_BYTES);
                put_u32(&mut body, bytes.len())?;
                body.extend_from_slice(bytes);
            },
        }
    }
    emit(out, ATTACHED, &body)
}

/// Write one committed placeholder frame.
pub(crate) fn write_canvas(
    out: &mut impl Write,
    placeholder: u64,
    frame: &CanvasFrame,
) -> io::Result<()> {
    let mut body = Vec::with_capacity(frame.pixels.len() + 28);
    body.extend_from_slice(&placeholder.to_be_bytes());
    body.extend_from_slice(&frame.width.to_be_bytes());
    body.extend_from_slice(&frame.height.to_be_bytes());
    body.extend_from_slice(&frame.generation.to_be_bytes());
    body.push(u8::from(frame.origin_clean));
    put_u32(&mut body, frame.pixels.len())?;
    body.extend_from_slice(&frame.pixels);
    emit(out, CANVAS, &body)
}

/// A bounds-checked reader over one frame body.
struct Body<'a> {
    bytes: &'a [u8],
}

impl<'a> Body<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.bytes.len() {
            return Err(invalid("truncated worker frame"));
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Ok(head)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> io::Result<u32> {
        let mut raw = [0; 4];
        raw.copy_from_slice(self.take(4)?);
        Ok(u32::from_be_bytes(raw))
    }
    fn u64(&mut self) -> io::Result<u64> {
        let mut raw = [0; 8];
        raw.copy_from_slice(self.take(8)?);
        Ok(u64::from_be_bytes(raw))
    }
    fn section(&mut self) -> io::Result<&'a [u8]> {
        let len = self.u32()? as usize;
        if len > MAX_SECTION {
            return Err(invalid("worker frame section too large"));
        }
        self.take(len)
    }
}

fn image_bytes(width: u32, height: u32, data: &[u8]) -> io::Result<()> {
    let expected = u64::from(width) * u64::from(height) * 4;
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > MAX_PIXELS
        || data.len() as u64 != expected
    {
        return Err(invalid("malformed worker image"));
    }
    Ok(())
}

fn attachments(body: &mut Body<'_>) -> io::Result<Attachments> {
    let count = body.u32()? as usize;
    if count > MAX_ATTACHMENTS {
        return Err(invalid("too many worker attachments"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        match body.u8()? {
            TAG_IMAGE => {
                let (width, height) = (body.u32()?, body.u32()?);
                let data = body.section()?;
                image_bytes(width, height, data)?;
                let (w, h) = (
                    u16::try_from(width).map_err(|_| invalid("malformed worker image"))?,
                    u16::try_from(height).map_err(|_| invalid("malformed worker image"))?,
                );
                let image = premultiplied_pixmap(data.to_vec(), w, h)
                    .map_err(|_| invalid("malformed worker image"))?;
                out.push(Attachment::Image(Arc::new(image)));
            },
            TAG_BYTES => out.push(Attachment::Bytes(body.section()?.into())),
            _ => return Err(invalid("unknown worker attachment")),
        }
    }
    Ok(Attachments(out))
}

/// Read one frame; `None` at a clean end of stream.
pub(crate) fn read_frame<T: DeserializeOwned + Attached>(
    input: &mut impl Read,
    max: usize,
) -> io::Result<Option<Frame<T>>> {
    read_bounded(input, max, MAX_BINARY)
}

fn read_bounded<T: DeserializeOwned + Attached>(
    input: &mut impl Read,
    max: usize,
    binary: usize,
) -> io::Result<Option<Frame<T>>> {
    let mut len = [0; 4];
    if input.read(&mut len[..1])? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut len[1..])?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > max.saturating_add(binary).saturating_add(1) {
        return Err(invalid("worker frame too large"));
    }
    let mut raw = vec![0; len];
    input.read_exact(&mut raw)?;
    let mut body = Body { bytes: &raw[1..] };
    let parse = |text: &[u8]| -> io::Result<T> {
        if text.len() > max {
            return Err(invalid("worker frame too large"));
        }
        serde_json::from_slice(text).map_err(io::Error::other)
    };
    let frame = match raw[0] {
        JSON => Frame::Message(parse(body.bytes)?),
        ATTACHED => {
            let text_len = body.u32()? as usize;
            let mut value = parse(body.take(text_len)?)?;
            value.put_attachments(attachments(&mut body)?);
            Frame::Message(value)
        },
        CANVAS => {
            let placeholder = body.u64()?;
            let (width, height, generation) = (body.u32()?, body.u32()?, body.u64()?);
            let origin_clean = body.take(1)?[0] != 0;
            let pixels = body.section()?;
            image_bytes(width, height, pixels)?;
            Frame::Canvas(
                placeholder,
                CanvasFrame {
                    width,
                    height,
                    generation,
                    pixels: pixels.into(),
                    origin_clean,
                },
            )
        },
        _ => return Err(invalid("unknown worker frame kind")),
    };
    Ok(Some(frame))
}

/// Read a plain JSON frame (the hello exchange).
pub(crate) fn read_json<T: DeserializeOwned>(
    input: &mut impl Read,
    max: usize,
) -> io::Result<Option<T>> {
    struct Plain<T>(T);
    impl<T> Attached for Plain<T> {
        fn take_attachments(&mut self) -> Attachments {
            Attachments::default()
        }
        fn put_attachments(&mut self, _: Attachments) {}
    }
    impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Plain<T> {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            T::deserialize(d).map(Plain)
        }
    }
    match read_bounded::<Plain<T>>(input, max, 0)? {
        None => Ok(None),
        Some(Frame::Message(Plain(value))) => Ok(Some(value)),
        Some(Frame::Canvas(..)) => Err(invalid("unexpected worker frame kind")),
    }
}
