// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::{borrow::Cow, ops::Range, sync::mpsc};

use super::*;
use webgl_api::{ClientBytes, Reply};

pub(super) fn client_byte_range(source: &ClientBytes) -> Result<&[u8], WebGlError> {
    let invalid = WebGlError::InvalidValue;
    if !matches!(source.element_bytes, 1 | 2 | 4 | 8) {
        return Err(invalid);
    }
    let element_bytes = u64::from(source.element_bytes);
    let start = source
        .element_offset
        .checked_mul(element_bytes)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or(invalid)?;
    let bytes = source.bytes.get(start..).ok_or(invalid)?;
    if source.element_length == 0 {
        return Ok(bytes);
    }
    let length =
        usize::try_from(u64::from(source.element_length) * element_bytes).map_err(|_| invalid)?;
    bytes.get(..length).ok_or(invalid)
}

pub(super) fn buffer_target(profile: Profile, value: u32) -> Result<BufferTarget, WebGlError> {
    match value {
        0x8892 => Ok(BufferTarget::ArrayBuffer),
        0x8893 => Ok(BufferTarget::ElementArrayBuffer),
        0x88ec if profile == Profile::WebGl2 => Ok(BufferTarget::PixelUnpackBuffer),
        uniform_buffers::TARGET if profile == Profile::WebGl2 => Ok(BufferTarget::UniformBuffer),
        feedback::BUFFER_TARGET if profile == Profile::WebGl2 => {
            Ok(BufferTarget::TransformFeedbackBuffer)
        },
        0x8f36 if profile == Profile::WebGl2 => Ok(BufferTarget::CopyReadBuffer),
        0x8f37 if profile == Profile::WebGl2 => Ok(BufferTarget::CopyWriteBuffer),
        _ => Err(WebGlError::InvalidEnum),
    }
}

impl BufferObject {
    pub(super) fn cpu_bytes(
        &self,
        canvas: &WebGlCanvas,
        range: Range<u64>,
    ) -> Result<Option<Cow<'_, [u8]>>, WebGlError> {
        if range.start > range.end || range.end > self.byte_len {
            return Err(WebGlError::InvalidOperation);
        }
        if range.is_empty() {
            return Ok(Some(Cow::Borrowed(&[])));
        }
        if !self.gpu_written {
            return Ok(self
                .bytes
                .as_ref()
                .map(|b| Cow::Borrowed(&b[range.start as usize..range.end as usize])));
        }
        let aligned_start = range.start & !3;
        let size = ((range.end + 3) & !3) - aligned_start;
        let staging = canvas.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WebGL buffer readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = canvas
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("WebGL buffer readback"),
            });
        encoder.copy_buffer_to_buffer(&self.buffer, aligned_start, &staging, 0, Some(size));
        canvas.queue.submit([encoder.finish()]);
        let (send, receive) = mpsc::channel();
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = send.send(result);
        });
        canvas
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|_| WebGlError::InvalidOperation)?;
        receive
            .recv()
            .ok()
            .and_then(Result::ok)
            .ok_or(WebGlError::InvalidOperation)?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|_| WebGlError::InvalidOperation)?;
        let start = (range.start - aligned_start) as usize;
        let end = (range.end - aligned_start) as usize;
        let result = mapped[start..end].to_vec();
        drop(mapped);
        staging.unmap();
        Ok(Some(Cow::Owned(result)))
    }
}

impl WebGlContext {
    pub(super) fn buffer_sub_data(
        &mut self,
        target: u32,
        offset: i64,
        source: &ClientBytes,
    ) -> Result<Reply, WebGlError> {
        let target = buffer_target(self.profile, target)?;
        let id = self
            .bound_buffer_for_target(target)
            .ok_or(WebGlError::InvalidOperation)?;
        if (target == BufferTarget::TransformFeedbackBuffer
            && self.feedback.bound().active.is_some())
            || (target != BufferTarget::TransformFeedbackBuffer && self.feedback.bound_output(id))
        {
            return Err(WebGlError::InvalidOperation);
        }
        let data = client_byte_range(source)?;
        let start = u64::try_from(offset).map_err(|_| WebGlError::InvalidValue)?;
        let buffer = self
            .buffers
            .get_mut(&id)
            .ok_or(WebGlError::InvalidOperation)?;
        let end = start
            .checked_add(data.len() as u64)
            .filter(|end| *end <= buffer.byte_len)
            .ok_or(WebGlError::InvalidValue)?;
        if data.is_empty() {
            return Ok(Reply::None);
        }
        let align = wgpu::COPY_BUFFER_ALIGNMENT;
        let aligned_start = start & !(align - 1);
        let aligned_end = end
            .checked_next_multiple_of(align)
            .ok_or(WebGlError::InvalidValue)?;
        let padded;
        let bytes = if aligned_start == start && aligned_end == end {
            data
        } else {
            let range = aligned_start..aligned_end.min(buffer.byte_len);
            let mut existing = buffer
                .cpu_bytes(&self.canvas, range)?
                .map(Cow::into_owned)
                .unwrap_or_default();
            existing.resize((aligned_end - aligned_start) as usize, 0);
            let offset = (start - aligned_start) as usize;
            existing[offset..offset + data.len()].copy_from_slice(data);
            padded = existing;
            &padded
        };
        self.canvas
            .queue
            .write_buffer(&buffer.buffer, aligned_start, bytes);
        self.canvas.queue.submit([]);
        buffer.gpu_written = true;
        buffer.bytes = None;
        Ok(Reply::None)
    }

    pub(super) fn get_buffer_sub_data(
        &self,
        target: BufferTarget,
        offset: i64,
        size: u64,
    ) -> Result<Vec<u8>, WebGlError> {
        let id = self
            .bound_buffer_for_target(target)
            .ok_or(WebGlError::InvalidOperation)?;
        if (target == BufferTarget::TransformFeedbackBuffer
            && self.feedback.bound().active.is_some())
            || (self.feedback.bound_output(id)
                && (target != BufferTarget::TransformFeedbackBuffer
                    || self.feedback_buffer_conflicts(id)))
        {
            return Err(WebGlError::InvalidOperation);
        }
        let offset = u64::try_from(offset).map_err(|_| WebGlError::InvalidValue)?;
        let end = offset
            .checked_add(size)
            .ok_or(WebGlError::InvalidOperation)?;
        let buffer = self.buffers.get(&id).ok_or(WebGlError::InvalidOperation)?;
        Ok(buffer
            .cpu_bytes(&self.canvas, offset..end)?
            .map_or_else(|| vec![0; size as usize], Cow::into_owned))
    }
}
