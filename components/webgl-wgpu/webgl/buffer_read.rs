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
        0x88eb if profile == Profile::WebGl2 => Ok(BufferTarget::PixelPackBuffer),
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
        let staging = allocation::checked(&canvas.device, || {
            canvas.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("WebGL buffer readback"),
                size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })?;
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

    pub(super) fn mark_gpu_modified(&mut self) {
        self.gpu_written = true;
        self.bytes = None;
    }

    // A partial patch cannot recover unknown GPU bytes. A complete overwrite
    // can, and a size-only store has a known, implicit zero-filled prefix/tail.
    fn prepare_patch(&mut self, length: u64) -> Result<(), WebGlError> {
        if self.bytes.is_none() && (!self.gpu_written || length == self.byte_len) {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(self.byte_len as usize)
                .map_err(|_| WebGlError::OutOfMemory)?;
            bytes.resize(self.byte_len as usize, 0);
            self.bytes = Some(bytes);
        }
        Ok(())
    }

    fn patch(&mut self, range: Range<u64>, data: Option<&[u8]>) {
        if let Some(bytes) = self.bytes.as_mut() {
            let dest = &mut bytes[range.start as usize..range.end as usize];
            match data {
                Some(data) => dest.copy_from_slice(data),
                None => dest.fill(0),
            }
            self.gpu_written = false;
        }
    }

    pub(super) fn write_bytes(
        &mut self,
        canvas: &WebGlCanvas,
        start: u64,
        data: &[u8],
    ) -> Result<(), WebGlError> {
        let end = start
            .checked_add(data.len() as u64)
            .filter(|end| *end <= self.byte_len)
            .ok_or(WebGlError::InvalidValue)?;
        if data.is_empty() {
            return Ok(());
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
            // Only the edge words can have bytes to preserve. Never stage
            // the region being replaced, even if a GPU writer owned it.
            let length = (aligned_end - aligned_start) as usize;
            let mut upload = Vec::new();
            upload
                .try_reserve_exact(length)
                .map_err(|_| WebGlError::OutOfMemory)?;
            upload.resize(length, 0);
            for edge in [aligned_start..start, end..aligned_end.min(self.byte_len)] {
                let offset = (edge.start - aligned_start) as usize;
                if !edge.is_empty()
                    && let Some(old) = self.cpu_bytes(canvas, edge)?
                {
                    upload[offset..offset + old.len()].copy_from_slice(&old);
                }
            }
            let offset = (start - aligned_start) as usize;
            upload[offset..offset + data.len()].copy_from_slice(data);
            padded = upload;
            &padded
        };
        self.prepare_patch(data.len() as u64)?;
        allocation::checked(&canvas.device, || {
            canvas
                .queue
                .write_buffer(&self.buffer, aligned_start, bytes);
            canvas.queue.submit([]);
        })?;
        self.patch(start..end, Some(data));
        Ok(())
    }
}

impl WebGlContext {
    pub(super) fn buffer_parameter(&self, target: u32, pname: u32) -> Result<Reply, WebGlError> {
        let target = buffer_target(self.profile, target)?;
        if !matches!(pname, 0x8764 | 0x8765) {
            return Err(WebGlError::InvalidEnum);
        }
        let id = self
            .bound_buffer_for_target(target)
            .ok_or(WebGlError::InvalidOperation)?;
        let store = self.buffers.get(&id);
        Ok(Reply::Int(match pname {
            0x8764 => store.map_or(0, |buffer| buffer.byte_len) as i64,
            _ => i64::from(store.map_or(super::objects::STATIC_DRAW, |buffer| buffer.usage)),
        }))
    }

    pub(super) fn buffer_sub_data(
        &mut self,
        target: u32,
        offset: i64,
        source: &ClientBytes,
    ) -> Result<Reply, WebGlError> {
        let target = buffer_target(self.profile, target)?;
        let id = self.transfer_buffer_binding(target)?;
        let data = client_byte_range(source)?;
        let start = u64::try_from(offset).map_err(|_| WebGlError::InvalidValue)?;
        match self.buffers.get_mut(&id) {
            Some(buffer) => buffer.write_bytes(&self.canvas, start, data)?,
            None if start == 0 && data.is_empty() => {},
            None => return Err(WebGlError::InvalidValue),
        }
        Ok(Reply::None)
    }

    pub(super) fn copy_buffer_sub_data(
        &mut self,
        read_target: u32,
        write_target: u32,
        read_offset: i64,
        write_offset: i64,
        size: i64,
    ) -> Result<(), WebGlError> {
        let read_target = buffer_target(self.profile, read_target)?;
        let write_target = buffer_target(self.profile, write_target)?;
        let read = self.transfer_buffer_binding(read_target)?;
        let write = self.transfer_buffer_binding(write_target)?;
        if self.buffer_types.get(&read) != self.buffer_types.get(&write) {
            return Err(WebGlError::InvalidOperation);
        }
        let invalid = WebGlError::InvalidValue;
        let size = u64::try_from(size).map_err(|_| invalid)?;
        let read_offset = u64::try_from(read_offset).map_err(|_| invalid)?;
        let write_offset = u64::try_from(write_offset).map_err(|_| invalid)?;
        let source = self.buffers.get(&read);
        let destination = self.buffers.get(&write);
        let read_end = read_offset
            .checked_add(size)
            .filter(|end| *end <= source.map_or(0, |buffer| buffer.byte_len))
            .ok_or(invalid)?;
        let write_end = write_offset
            .checked_add(size)
            .filter(|end| *end <= destination.map_or(0, |buffer| buffer.byte_len))
            .ok_or(invalid)?;
        if size == 0 {
            return Ok(());
        }
        if read == write && read_offset < write_end && write_offset < read_end {
            return Err(invalid);
        }
        let (Some(source), Some(destination)) = (source, destination) else {
            return Err(invalid);
        };

        let align = wgpu::COPY_BUFFER_ALIGNMENT;
        if read != write && (read_offset | write_offset | size).is_multiple_of(align) {
            let mut encoder =
                self.canvas
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("WebGL buffer copy"),
                    });
            encoder.copy_buffer_to_buffer(
                &source.buffer,
                read_offset,
                &destination.buffer,
                write_offset,
                Some(size),
            );
            let [Some(source), Some(dest)] = self.buffers.get_disjoint_mut([&read, &write]) else {
                unreachable!("validated distinct buffers")
            };
            if !source.gpu_written {
                dest.prepare_patch(size)?;
            }
            allocation::checked(&self.canvas.device, || {
                self.canvas.queue.submit([encoder.finish()])
            })?;
            if source.gpu_written {
                dest.mark_gpu_modified();
            } else {
                let data = source
                    .bytes
                    .as_ref()
                    .map(|b| &b[read_offset as usize..read_end as usize]);
                dest.patch(write_offset..write_end, data);
            }
        } else {
            let data = source
                .cpu_bytes(&self.canvas, read_offset..read_end)?
                .map_or_else(|| vec![0; size as usize], Cow::into_owned);
            self.buffers
                .get_mut(&write)
                .unwrap()
                .write_bytes(&self.canvas, write_offset, &data)?;
        }
        Ok(())
    }

    fn transfer_buffer_binding(&self, target: BufferTarget) -> Result<WebGlBufferId, WebGlError> {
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
        Ok(id)
    }

    pub(super) fn get_buffer_sub_data(
        &self,
        target: BufferTarget,
        offset: i64,
        size: u64,
    ) -> Result<Vec<u8>, WebGlError> {
        let id = self.transfer_buffer_binding(target)?;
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
