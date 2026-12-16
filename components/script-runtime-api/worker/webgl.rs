// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! A dedicated worker borrows its owner's graphics service, not its device
//! handles. The worker-scoped native contexts stay on the owner's thread.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use webgl_api::{Command, Reply};

use super::*;
use crate::attachments::Attachment;
use crate::webgl::{WebGlFactory, WebGlHandler};
use crate::worker_wire::MAX_WEBGL_PACKET_BYTES;

mod wire {
    include!(concat!(env!("OUT_DIR"), "/worker_webgl_types.rs"));
}

#[derive(Serialize, Deserialize)]
struct Request {
    generation: u64,
    operation: Operation,
}

#[derive(Serialize, Deserialize)]
enum Operation {
    Create(wire::ContextRequest),
    Dispatch { id: u64, command: wire::Command },
}

#[derive(Serialize, Deserialize)]
enum Answer {
    Created(Option<u64>),
    Dispatched(wire::Reply),
    Unavailable,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) enum DeviceTransition {
    Lost(u64),
    Restored,
}

#[derive(Default)]
pub(super) struct OwnedContexts {
    next_id: u64,
    generation: u64,
    entries: HashMap<u64, Box<dyn WebGlHandler>>,
}

impl OwnedContexts {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    fn execute(&mut self, request: Request, factory: Option<&mut WebGlFactory>) -> Answer {
        if request.generation != self.generation {
            return Answer::Unavailable;
        }
        match request.operation {
            Operation::Create(request) => {
                let id = factory
                    .and_then(|factory| factory(request.into()))
                    .and_then(|context| {
                        let id = self.next_id.checked_add(1)?;
                        self.next_id = id;
                        self.entries.insert(id, context);
                        Some(id)
                    });
                Answer::Created(id)
            },
            Operation::Dispatch { id, command } => {
                let Some(context) = self.entries.get_mut(&id) else {
                    return Answer::Unavailable;
                };
                let command = Command::from(command);
                let retire = matches!(command, Command::LoseContext);
                let mut reply = context.dispatch(command);
                if retire {
                    self.entries.remove(&id);
                }
                // A remote runtime owns no keys in the parent's compositor.
                if let Reply::DrawingBuffer {
                    external_texture_key,
                    ..
                } = &mut reply
                {
                    *external_texture_key = None;
                }
                Answer::Dispatched(reply.into())
            },
        }
    }
}

fn packet(value: &impl Serialize) -> Option<Attachments> {
    let bytes = postcard::to_stdvec(value).ok()?;
    if bytes.len() > MAX_WEBGL_PACKET_BYTES {
        return None;
    }
    Some(Attachments(vec![Attachment::Bytes(bytes.into())]))
}

fn decode<T: DeserializeOwned>(packet: &Attachments) -> Option<T> {
    let [Attachment::Bytes(bytes)] = packet.0.as_slice() else {
        return None;
    };
    if bytes.len() > MAX_WEBGL_PACKET_BYTES {
        return None;
    }
    let (value, tail) = postcard::take_from_bytes(bytes).ok()?;
    tail.is_empty().then_some(value)
}

/// Runs on the page's runtime thread, so the same WebGlHost factory owns
/// window and worker contexts. A worker can only address its own entries.
pub(super) fn serve(host: &SharedHost, requests: Vec<(usize, u64, Attachments)>) -> usize {
    let work = requests.len();
    let mut host = host.borrow_mut();
    let HostState {
        workers,
        webgl_factory,
        webgl_suspended,
        ..
    } = &mut *host;
    for (index, request_id, data) in requests {
        let Some(worker) = workers.get_mut(index).filter(|worker| worker.alive) else {
            continue;
        };
        let answer = if *webgl_suspended {
            Answer::Unavailable
        } else {
            decode(&data).map_or(Answer::Unavailable, |request| {
                worker.webgl.execute(request, webgl_factory.as_mut())
            })
        };
        let data = packet(&answer)
            .or_else(|| packet(&Answer::Unavailable))
            .expect("empty WebGL reply fits in a worker frame");
        send(worker, ToWorker::WebGl(request_id, data));
    }
    work
}

fn send(worker: &mut WorkerHandle, message: ToWorker) {
    worker.idle = false;
    worker.sent.fetch_add(1, Ordering::Release);
    if worker.tx.send(message).is_err() {
        worker.sent.fetch_sub(1, Ordering::Release);
    }
}

pub(crate) fn device_transition(host: &mut HostState, lost: bool) {
    for worker in host.workers.iter_mut().filter(|worker| worker.alive) {
        let transition = if lost {
            worker.webgl.clear();
            worker.webgl.generation = worker.webgl.generation.wrapping_add(1);
            DeviceTransition::Lost(worker.webgl.generation)
        } else {
            DeviceTransition::Restored
        };
        send(worker, ToWorker::WebGlDevice(transition));
    }
}

pub(super) fn apply_device_transitions<E: ScriptEngine>(
    runtime: &mut Runtime<E>,
    link: &Rc<RefCell<WorkerLink>>,
) -> usize {
    let events = std::mem::take(&mut link.borrow_mut().webgl_transitions);
    let count = events.len();
    for event in events {
        match event {
            DeviceTransition::Lost(generation) => {
                link.borrow_mut().webgl_generation = generation;
                let _ = runtime.webgl_device_lost();
            },
            DeviceTransition::Restored => {
                let _ = runtime.webgl_device_restored();
            },
        }
    }
    count
}

struct RemoteContext {
    link: Rc<RefCell<WorkerLink>>,
    id: u64,
}

impl WebGlHandler for RemoteContext {
    fn dispatch(&mut self, command: Command) -> Reply {
        match call(
            &self.link,
            Operation::Dispatch {
                id: self.id,
                command: command.into(),
            },
        ) {
            Some(Answer::Dispatched(reply)) => reply.into(),
            _ => Reply::Null,
        }
    }
}

pub(super) fn proxy_factory(link: Rc<RefCell<WorkerLink>>) -> WebGlFactory {
    Box::new(
        move |request| match call(&link, Operation::Create(request.into())) {
            Some(Answer::Created(Some(id))) => Some(Box::new(RemoteContext {
                link: link.clone(),
                id,
            })),
            _ => None,
        },
    )
}

fn call(link: &Rc<RefCell<WorkerLink>>, operation: Operation) -> Option<Answer> {
    let mut link = link.borrow_mut();
    if link.closed() {
        return None;
    }
    let data = packet(&Request {
        generation: link.webgl_generation,
        operation,
    })?;
    let id = link.next_req;
    link.next_req += 1;
    if link.tx.send(FromWorker::WebGl(id, data)).is_err() {
        link.terminated = true;
        return None;
    }
    link.notify();
    // Like IndexedDB, the command may already have taken effect. Only
    // termination, not a wall-time retry, can cancel a synchronous wait.
    loop {
        let message = match link.rx.recv() {
            Ok(message) => message,
            Err(_) => {
                link.terminated = true;
                return None;
            },
        };
        link.consumed += 1;
        match message {
            ToWorker::WebGl(reply_id, data) if reply_id == id => return decode(&data),
            ToWorker::Terminate => {
                link.terminated = true;
                return None;
            },
            other => link.receive(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_float_bits_and_rejects_trailing_data() {
        let bits = [0x8000_0000, 0x7fc1_2345, 0x7f80_0000, 0xff80_0000];
        let request = Request {
            generation: 3,
            operation: Operation::Dispatch {
                id: 17,
                command: Command::ClearColor(bits.map(f32::from_bits)).into(),
            },
        };
        let packet = packet(&request).unwrap();
        let Some(Request {
            generation: 3,
            operation: Operation::Dispatch { id: 17, command },
        }) = decode(&packet)
        else {
            panic!("lost request identity")
        };
        let Command::ClearColor(channels) = Command::from(command) else {
            panic!("changed command variant");
        };
        assert_eq!(channels.map(f32::to_bits), bits);

        let [Attachment::Bytes(bytes)] = packet.0.as_slice() else {
            panic!("not one binary section")
        };
        let mut extra = bytes.to_vec();
        extra.push(0);
        assert!(decode::<Request>(&Attachments(vec![Attachment::Bytes(extra.into())])).is_none());
    }

    #[test]
    fn a_worker_cannot_address_a_foreign_or_pre_loss_context() {
        let dispatch = |id, generation| Request {
            generation,
            operation: Operation::Dispatch {
                id,
                command: Command::IsContextLost.into(),
            },
        };
        struct Live;
        impl WebGlHandler for Live {
            fn dispatch(&mut self, _: Command) -> Reply {
                Reply::Bool(false)
            }
        }
        let mut owner = OwnedContexts::default();
        let mut peer = OwnedContexts::default();
        owner.entries.insert(1, Box::new(Live));
        peer.entries.insert(2, Box::new(Live));
        assert!(matches!(
            owner.execute(dispatch(1, 0), None),
            Answer::Dispatched(_)
        ));
        assert!(matches!(
            owner.execute(dispatch(2, 0), None),
            Answer::Unavailable
        ));
        assert!(matches!(
            peer.execute(dispatch(1, 0), None),
            Answer::Unavailable
        ));
        owner.entries.insert(4, Box::new(Live));
        let lose = |generation| Request {
            generation,
            operation: Operation::Dispatch {
                id: 4,
                command: Command::LoseContext.into(),
            },
        };
        assert!(matches!(owner.execute(lose(1), None), Answer::Unavailable));
        assert!(owner.entries.contains_key(&4));
        assert!(matches!(owner.execute(lose(0), None), Answer::Dispatched(_)));
        assert!(!owner.entries.contains_key(&4));
        assert!(owner.entries.contains_key(&1));
        assert!(peer.entries.contains_key(&2));
        owner.clear();
        owner.generation = 1;
        owner.entries.insert(3, Box::new(Live));
        assert!(matches!(
            owner.execute(dispatch(1, 1), None),
            Answer::Unavailable
        ));
        assert!(matches!(
            owner.execute(dispatch(3, 0), None),
            Answer::Unavailable
        ));
        assert!(matches!(
            owner.execute(dispatch(3, 1), None),
            Answer::Dispatched(_)
        ));
    }
}
