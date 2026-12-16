// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! One context factory and one plain-data dispatch boundary for WebGL.

use std::cell::RefCell;

use crate::HostState;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};
use webgl_api::{ColorBufferCommand, Command, ContextRequest, Reply};

mod commands;
mod offscreen;

/// Mints a fresh context. A refusal leaves no entry in the runtime registry.
pub type WebGlFactory = Box<dyn FnMut(ContextRequest) -> Option<Box<dyn WebGlHandler>>>;

pub trait WebGlHandler {
    fn dispatch(&mut self, command: Command) -> Reply;
}

pub(crate) struct ContextSlot {
    handler: Box<dyn WebGlHandler>,
    external_texture_key: Option<u64>,
    pending_completions: bool,
    drawing_buffer: [u32; 2],
    offscreen: Option<offscreen::Placeholder>,
}

impl ContextSlot {
    fn new(handler: Box<dyn WebGlHandler>) -> Self {
        let mut slot = Self {
            handler,
            external_texture_key: None,
            pending_completions: false,
            drawing_buffer: [0, 0],
            offscreen: None,
        };
        slot.dispatch(Command::DrawingBufferInfo);
        slot
    }

    fn dispatch(&mut self, command: Command) -> Reply {
        let updates_drawing_buffer =
            matches!(command, Command::DrawingBufferInfo | Command::Resize { .. });
        let creates_sync = matches!(command, Command::FenceSync { .. });
        let ends_query = matches!(command, Command::Query(webgl_api::QueryCommand::End { .. }));
        let writes_frame = matches!(
            command,
            Command::Clear(_) | Command::DrawArrays { .. } | Command::DrawArraysInstanced { .. }
                | Command::DrawElements { .. } | Command::DrawElementsInstanced { .. } | Command::Resize { .. }
                | Command::ColorBuffers(
                    ColorBufferCommand::ClearBuffer { .. } | ColorBufferCommand::BlitFramebuffer { .. }
                )
        );
        let reply = self.handler.dispatch(command);
        if let Some(frame) = &mut self.offscreen {
            frame.dirty |= writes_frame && !matches!(reply, Reply::Null);
        }
        self.pending_completions |= (creates_sync && matches!(reply, Reply::Object(_)))
            || (ends_query && matches!(reply, Reply::None));
        if updates_drawing_buffer {
            if let Reply::DrawingBuffer { width, height, external_texture_key } = &reply {
                self.drawing_buffer = [*width, *height];
                self.external_texture_key = *external_texture_key;
            } else {
                self.drawing_buffer = [0, 0];
                self.external_texture_key = None;
            }
        }
        reply
    }
}

impl HostState {
    /// A host LRU eviction can originate in another document. Retire just
    /// the affected handlers before invoking any page listeners. A simulated
    /// loss has already taken its slot; device loss clears the whole registry.
    pub(crate) fn take_lost_webgl_contexts(&mut self) -> Vec<usize> {
        let mut lost = Vec::new();
        for (index, slot) in self.webgl_contexts.iter_mut().enumerate() {
            if let Some(context) = slot {
                if matches!(context.dispatch(Command::IsContextLost), Reply::Bool(true)) {
                    *slot = None;
                    lost.push(index);
                }
            }
        }
        lost
    }

    /// Trusted compositor keys in this runtime's live context registry.
    pub fn webgl_texture_keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.webgl_contexts
            .iter()
            .flatten()
            .filter_map(|slot| slot.external_texture_key)
    }

    pub fn has_live_webgl_contexts(&self) -> bool {
        self.webgl_contexts.iter().any(Option::is_some)
    }
}

fn create_webgl_context<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    request: ContextRequest,
    existing: Option<usize>,
) -> Option<usize> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let mut host = cell.borrow_mut();
    if host.webgl_suspended {
        return None;
    }
    let HostState {
        webgl_factory,
        webgl_contexts,
        ..
    } = &mut *host;
    let factory = webgl_factory.as_mut()?;
    if let Some(index) = existing {
        let slot = webgl_contexts.get_mut(index)?;
        if slot.is_some() {
            return None;
        }
        *slot = Some(ContextSlot::new(factory(request)?));
        return Some(index);
    }
    webgl_contexts.push(Some(ContextSlot::new(factory(request)?)));
    Some(webgl_contexts.len() - 1)
}

fn with_webgl_ctx<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: Option<usize>,
    command: Command,
) -> Reply {
    let Some(data) = cx.host_data() else {
        return Reply::Null;
    };
    let Some(cell) = data.downcast_ref::<RefCell<HostState>>() else {
        return Reply::Null;
    };
    let mut host = cell.borrow_mut();
    let Some(slot) = index.and_then(|index| host.webgl_contexts.get_mut(index)) else {
        return Reply::Null;
    };
    // A simulated loss retires only this drawing buffer and its resources.
    // Keep the index reserved for the same JS context on restoration.
    if matches!(command, Command::LoseContext) {
        return slot.take().map_or(Reply::Null, |mut context| context.dispatch(command));
    }
    slot.as_mut().map_or(Reply::Null, |context| context.dispatch(command))
}

pub(crate) fn install_webgl_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<commands::CreateContext>("__webgl_create_context", 5)?;
    engine.set_function::<commands::RestoreContext>("__webgl_restore_context", 6)?;
    engine.set_function::<commands::Dispatch>("__webgl_dispatch", 12)?;
    engine.set_function::<offscreen::AttachPlaceholder>("__webgl_attach_placeholder", 2)?;
    engine.eval(concat!(
        "(function() { 'use strict';\n",
        include_str!("bootstrap.js"),
        include_str!("shader-precision.js"),
        include_str!("canvas-bridge.js"),
        include_str!("framebuffers.js"),
        include_str!("depth.js"),
        include_str!("blend.js"),
        include_str!("raster-state.js"),
        include_str!("color-buffers.js"),
        include_str!("read-pixels.js"),
        include_str!("uniforms.js"),
        include_str!("stencil.js"),
        include_str!("textures.js"),
        include_str!("vertex-arrays.js"),
        include_str!("vertex-extensions.js"),
        include_str!("sync.js"),
        include_str!("feedback.js"),
        include_str!("uniform-blocks.js"),
        include_str!("queries.js"),
        include_str!("samplers.js"),
        include_str!("extensions.js"),
        include_str!("compressed.js"),
        "\nexposeBaseMixin();",
        "\n})();"
    ))?;
    Ok(())
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub(crate) fn publish_webgl_completions(&mut self) {
        let hosts: Vec<_> = {
            let agent = self.agent.borrow();
            if agent.event_task_depth.get() != 0 || agent.performing_microtask_checkpoint.get() {
                return;
            }
            agent
                .host_lifetimes
                .iter()
                .filter_map(|host| host.upgrade())
                .collect()
        };
        if !hosts.iter().any(|host| {
            let host = host.borrow();
            host.webgl_contexts.iter().flatten().any(|slot| {
                slot.pending_completions || (host.worker_link.is_none()
                    && slot.offscreen.as_ref().is_some_and(|frame| frame.dirty))
            })
        }) {
            return;
        }
        // If the embedder hasn't drained the previous task yet, its jobs
        // must still see that task's fence and query status.
        self.perform_microtask_checkpoint();
        for host in hosts {
            let mut host = host.borrow_mut();
            if host.worker_link.is_none() {
                for (placeholder, frame) in host.take_webgl_frames() {
                    let _ = host.canvas.receive_frame(placeholder, frame);
                }
            }
            for slot in host.webgl_contexts.iter_mut().flatten() {
                if slot.pending_completions {
                    slot.pending_completions = matches!(
                        slot.dispatch(Command::PublishCompletions),
                        Reply::Bool(true)
                    );
                }
            }
        }
    }

    /// Release every backing handler before the host acknowledges device loss.
    /// Give every live realm its lost state before calling the first listener.
    pub fn webgl_device_lost(&mut self) -> Result<(), script_engine_api::RealmError> {
        let realms: Vec<_> = self.agent.borrow().hosts.keys().copied().collect();
        let hosts = self.agent.borrow().host_lifetimes.clone();
        for weak in hosts {
            if let Some(host) = weak.upgrade() {
                let mut host = host.borrow_mut();
                host.webgl_suspended = true;
                for context in &mut host.webgl_contexts {
                    *context = None;
                }
                crate::worker::webgl_device_transition(&mut host, true);
            }
        }
        for phase in ["mark-lost", "notify-lost"] {
            for &realm in &realms {
                if self.agent.borrow().hosts.contains_key(&realm) {
                    self.call_event_task(realm, "__webglDeviceTransition", &[phase])?;
                }
            }
        }
        self.perform_microtask_checkpoint();
        Ok(())
    }

    /// The host has installed its replacement device in the shared factory.
    pub fn webgl_device_restored(&mut self) -> Result<(), script_engine_api::RealmError> {
        let realms: Vec<_> = self.agent.borrow().hosts.keys().copied().collect();
        for realm in realms {
            let Some(host) = self.agent.borrow().hosts.get(&realm).cloned() else {
                continue;
            };
            {
                let mut host = host.borrow_mut();
                host.webgl_suspended = false;
                crate::worker::webgl_device_transition(&mut host, false);
            }
            self.call_event_task(realm, "__webglDeviceTransition", &["restore"])?;
        }
        self.perform_microtask_checkpoint();
        Ok(())
    }
}
