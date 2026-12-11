// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::{borrow::Cow, ops::Range, sync::mpsc};

use super::*;

pub(super) fn buffer_target(profile: Profile, value: u32) -> Result<BufferTarget, WebGlError> {
    match value {
        0x8892 => Ok(BufferTarget::ArrayBuffer),
        0x8893 => Ok(BufferTarget::ElementArrayBuffer),
        0x88ec if profile == Profile::WebGl2 => Ok(BufferTarget::PixelUnpackBuffer),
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
