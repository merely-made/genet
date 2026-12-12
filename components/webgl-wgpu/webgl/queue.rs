// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Raster work can wait until a queue observation or resource mutation.
//! Raw queue access is a barrier, including readbacks, uploads and queries.

use super::{WebGlError, allocation};
use std::cell::{Cell, RefCell};

const BATCH_SIZE: usize = 64;

#[derive(Default)]
struct Pending {
    commands: Vec<wgpu::CommandBuffer>,
    // Command buffers hold raw wgpu handles. Keep transient GL stores
    // charged until submission, including expanded indices and conversion.
    inputs: Vec<allocation::Buffer>,
    attachments: Vec<allocation::Texture>,
    upload: Option<allocation::Buffer>,
    cursor: u64,
}

pub(crate) struct DrawQueue {
    device: crate::WebGlDevice,
    raw: wgpu::Queue,
    pending: RefCell<Pending>,
    error: Cell<Option<WebGlError>>,
}

impl DrawQueue {
    pub(crate) fn new(device: crate::WebGlDevice, raw: wgpu::Queue) -> Self {
        Self {
            device,
            raw,
            pending: RefCell::default(),
            error: Cell::default(),
        }
    }

    pub(super) fn take_error(&self) -> Option<WebGlError> {
        self.error.take()
    }

    pub(super) fn raster(
        &self,
        command: wgpu::CommandBuffer,
        vertices: Vec<super::vertex_inputs::VertexInput>,
        indices: Option<super::vertex_inputs::IndexedInput>,
        attachment: Option<allocation::Texture>,
    ) {
        {
            let mut pending = self.pending.borrow_mut();
            pending
                .inputs
                .extend(vertices.into_iter().map(|input| input.buffer));
            pending.inputs.extend(indices.map(|input| input.buffer));
            pending.attachments.extend(attachment);
        }
        self.enqueue(command);
    }

    pub(super) fn enqueue(&self, command: wgpu::CommandBuffer) {
        self.pending.borrow_mut().commands.push(command);
        if self.pending.borrow().commands.len() >= BATCH_SIZE {
            self.flush();
        }
    }

    // write_buffer uploads run before *all* commands in a submission.
    // When a prior draw still needs the previous value, copy from a
    // distinct range in a reusable upload buffer at this point in order.
    pub(super) fn uniform(&self, target: &wgpu::Buffer, data: &[u8]) -> Result<(), WebGlError> {
        let size = data.len() as u64;
        let capacity = self.device.limits().max_uniform_buffer_binding_size;
        let mut pending = self.pending.borrow_mut();
        let needs_space = pending.upload.is_none()
            && self.device.limit().saturating_sub(self.device.live_bytes()) < capacity;
        if pending.commands.is_empty() || pending.cursor + size > capacity || needs_space {
            drop(pending);
            self.flush();
            return allocation::checked(&self.device, || self.raw.write_buffer(target, 0, data));
        }
        let offset = pending.cursor;
        if pending.upload.is_none() {
            pending.upload = Some(allocation::buffer(
                &self.device,
                "WebGL batched uniforms",
                capacity,
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            )?);
        }
        let source = pending.upload.as_ref().unwrap();
        let copy = allocation::checked(&self.device, || {
            self.raw.write_buffer(source, offset, data);
            let mut encoder = self.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(source, offset, target, 0, size);
            encoder.finish()
        })?;
        pending.cursor += size;
        drop(pending);
        self.enqueue(copy);
        Ok(())
    }

    pub(crate) fn flush(&self) {
        let mut pending = self.pending.borrow_mut();
        if pending.commands.is_empty() {
            return;
        }
        pending.cursor = 0;
        if let Err(error) =
            allocation::checked(&self.device, || self.raw.submit(pending.commands.drain(..)))
        {
            self.error.set(Some(error));
        }
        pending.inputs.clear();
        pending.attachments.clear();
    }

    #[cfg(test)]
    pub(super) fn pending(&self) -> usize {
        self.pending.borrow().commands.len()
    }
}

impl std::ops::Deref for DrawQueue {
    type Target = wgpu::Queue;
    fn deref(&self) -> &Self::Target {
        self.flush();
        &self.raw
    }
}
