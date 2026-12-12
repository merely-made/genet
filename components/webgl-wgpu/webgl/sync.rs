// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::time::Duration;
use webgl_api::{Command, QueryCommand};

use super::{ObjectId, ObjectKind, WebGlContext, WebGlError};

pub(super) const MAX_CLIENT_WAIT_TIMEOUT_WEBGL: u32 = 0x9247;
pub(super) const MAX_SERVER_WAIT_TIMEOUT: u32 = 0x9111;
// Completion is only published between tasks, so a client wait must not
// block the script thread hoping to observe a change in its current task.
pub(super) const MAX_CLIENT_WAIT_TIMEOUT: u64 = 0;
const OBJECT_TYPE: u32 = 0x9112;
const SYNC_CONDITION: u32 = 0x9113;
const SYNC_STATUS: u32 = 0x9114;
const SYNC_FLAGS: u32 = 0x9115;
const SYNC_FENCE: u32 = 0x9116;
const SYNC_GPU_COMMANDS_COMPLETE: u32 = 0x9117;
const UNSIGNALED: u32 = 0x9118;
const SIGNALED: u32 = 0x9119;
const ALREADY_SIGNALED: u32 = 0x911a;
const TIMEOUT_EXPIRED: u32 = 0x911b;
pub(super) const WAIT_FAILED: u32 = 0x911d;
const SYNC_FLUSH_COMMANDS_BIT: u32 = 0x1;
const TIMEOUT_IGNORED: i64 = -1;

impl WebGlContext {
    pub(super) fn note_submission(&mut self, command: &Command) {
        // Any future command may submit work unless it is known to observe
        // state only. Keep a completed finish reusable across polling loops.
        if !matches!(
            command,
            Command::Finish
                | Command::ReadPixels { .. }
                | Command::GetParameter(_)
                | Command::GetBufferParameter { .. }
                | Command::GetSyncParameter { .. }
                | Command::ClientWaitSync { flags: 0, .. }
                | Command::Query(QueryCommand::Parameter { .. })
                | Command::PublishCompletions
        ) {
            self.finished = false;
        }
    }

    pub(super) fn fence_sync(
        &mut self,
        condition: u32,
        flags: u32,
    ) -> Result<ObjectId, WebGlError> {
        if condition != SYNC_GPU_COMMANDS_COMPLETE {
            return Err(WebGlError::InvalidEnum);
        }
        if flags != 0 {
            return Err(WebGlError::InvalidValue);
        }
        // Submitting even without a command buffer flushes pending writes and
        // gives this fence its own index on the GPU queue's timeline.
        let marker = self.canvas.queue.submit([]);
        self.pending_uploads = false;
        let id = self.allocate_object(ObjectKind::Sync);
        self.pending_syncs.insert(id.0, marker);
        Ok(id)
    }

    pub(super) fn publish_syncs(&mut self) -> bool {
        while let Some((_, marker)) = self.pending_syncs.first_key_value() {
            // Check the exact submission, not the current end of the shared
            // queue. The first pending fence covers all earlier submissions.
            let done = self.canvas.device.poll(wgpu::PollType::Wait {
                submission_index: Some(marker.clone()),
                timeout: Some(Duration::ZERO),
            });
            if done.is_err() {
                break;
            }
            self.pending_syncs.pop_first();
        }
        !self.pending_syncs.is_empty()
    }

    pub(super) fn client_wait_sync(
        &self,
        id: ObjectId,
        flags: u32,
        timeout: u64,
    ) -> Result<u32, WebGlError> {
        let id = self.require_object(id, ObjectKind::Sync)?;
        if flags & !SYNC_FLUSH_COMMANDS_BIT != 0 || timeout > MAX_CLIENT_WAIT_TIMEOUT {
            return Err(WebGlError::InvalidOperation);
        }
        if !self.pending_syncs.contains_key(&id) {
            return Ok(ALREADY_SIGNALED);
        }
        if flags & SYNC_FLUSH_COMMANDS_BIT != 0 {
            self.flush_commands();
        }
        Ok(TIMEOUT_EXPIRED)
    }

    pub(super) fn wait_sync(
        &self,
        id: ObjectId,
        flags: u32,
        timeout: i64,
    ) -> Result<(), WebGlError> {
        self.require_object(id, ObjectKind::Sync)?;
        if flags != 0 || timeout != TIMEOUT_IGNORED {
            return Err(WebGlError::InvalidValue);
        }
        // Cross-context sync is rejected. Same-context work is already
        // ordered after the marker by the shared GPU queue.
        Ok(())
    }

    pub(super) fn sync_parameter(&self, id: ObjectId, pname: u32) -> Result<u32, WebGlError> {
        let id = self.require_object(id, ObjectKind::Sync)?;
        match pname {
            OBJECT_TYPE => Ok(SYNC_FENCE),
            SYNC_CONDITION => Ok(SYNC_GPU_COMMANDS_COMPLETE),
            SYNC_FLAGS => Ok(0),
            SYNC_STATUS => Ok(if self.pending_syncs.contains_key(&id) {
                UNSIGNALED
            } else {
                SIGNALED
            }),
            _ => Err(WebGlError::InvalidEnum),
        }
    }

    pub(super) fn flush_commands(&self) {
        self.canvas.queue.submit([]);
    }

    pub(super) fn finish_commands(&mut self) -> Result<(), WebGlError> {
        self.canvas.queue.flush();
        if self.finished && !self.pending_uploads {
            return Ok(());
        }
        // Queued uploads need a submit. Otherwise wait on the existing
        // queue tail without adding a new empty batch to every gl.finish().
        let marker = self.pending_uploads.then(|| self.canvas.queue.submit([]));
        self.pending_uploads = false;
        self.canvas
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: marker,
                timeout: None,
            })
            .map_err(|_| WebGlError::InvalidOperation)?;
        self.finished = true;
        Ok(())
    }
}
