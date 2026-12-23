use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use genet_documents::ScriptWakeEvent;
use winit::event_loop::EventLoopProxy;

#[derive(Clone)]
pub(super) struct FrameWake {
    wanted: Arc<AtomicBool>,
    event_loop: EventLoopProxy,
}

impl FrameWake {
    pub(super) fn new(event_loop: EventLoopProxy) -> Self {
        Self {
            wanted: Arc::new(AtomicBool::new(false)),
            event_loop,
        }
    }

    pub(super) fn take(&self) -> bool {
        self.wanted.swap(false, Ordering::AcqRel)
    }

    pub(super) fn notify(&self, event: ScriptWakeEvent) {
        match event {
            ScriptWakeEvent::Wake {
                source,
                generation,
                resource,
            } => {
                let resource = labelled(resource);
                eprintln!("ortet: receipt wake source={source} generation={generation}{resource}");
                self.wanted.store(true, Ordering::Release);
                self.event_loop.wake_up();
            },
            ScriptWakeEvent::Stale {
                source,
                generation,
                active_generation,
                resource,
            } => {
                let resource = labelled(resource);
                eprintln!(
                    "ortet: receipt stale-completion dropped source={source} generation={generation} active={active_generation}{resource}"
                );
            },
        }
    }
}

fn labelled(resource: Option<String>) -> String {
    resource.map_or_else(String::new, |resource| format!(" resource={resource}"))
}
