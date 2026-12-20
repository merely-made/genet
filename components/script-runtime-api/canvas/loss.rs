use super::{CanvasRegistry, admissible};
use genet_canvas2d::{CanvasBackendPolicy, make_surface};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Loss {
    #[default]
    Live,
    Lost,
    Restoring,
}

impl CanvasRegistry {
    pub(crate) fn poll_loss(&mut self) -> (Vec<u32>, Vec<u32>) {
        let (policy, gpu) = (self.policy, self.gpu.clone());
        let (mut lost, mut restored) = (Vec::new(), Vec::new());
        for (id, entry) in &mut self.entries {
            match entry.loss {
                Loss::Live if entry.context.lost() => {
                    entry.context.reset();
                    entry.loss = Loss::Lost;
                    lost.push(*id);
                },
                Loss::Restoring => {
                    let (width, height) = entry.lost_size.unwrap_or_else(|| entry.context.size());
                    let factory = gpu.as_deref().filter(|_| entry.gpu);
                    let surface = if !admissible(width, height) {
                        None
                    } else if policy == CanvasBackendPolicy::PreferGpu {
                        factory.and_then(|f| f.gpu(width, height))
                    } else {
                        make_surface(policy, None, width, height)
                    };
                    if let Some(surface) = surface {
                        entry.context.restore_surface(surface);
                        entry.lost_size = None;
                        entry.bitmap = None;
                        entry.loss = Loss::Live;
                        restored.push(*id);
                    }
                },
                _ => {},
            }
        }
        (lost, restored)
    }

    fn request_restore(&mut self, id: u32) {
        if let Some(entry) = self.entries.get_mut(&id) {
            if entry.loss == Loss::Lost {
                entry.loss = Loss::Restoring;
            }
        }
    }
}

pub(crate) struct Restore;

impl<E: ScriptEngine> NativeFn<E> for Restore {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let id = cx.value_to_number(&value)?;
        if let (Some(host), true) = (
            crate::dom::adoption::current_host(cx),
            id.is_finite() && id >= 0.0,
        ) {
            host.borrow_mut().canvas.request_restore(id as u32);
        }
        Ok(cx.undefined())
    }
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub fn pump_canvas_loss(&mut self) -> usize {
        let mut realms = vec![(self.top_realm(), self.host.clone())];
        realms.extend(self.child_hosts());
        let mut work = 0;
        for (realm, host) in realms {
            let retired = host.borrow_mut().take_lost_webgl_contexts();
            work += retired.len();
            for index in retired {
                let _ = self.call_task(realm, "__webglDeviceTransition", &["evict", &index.to_string()]);
            }
            let (lost, restored) = host.borrow_mut().canvas.poll_loss();
            if lost.is_empty() && restored.is_empty() {
                continue;
            }
            work += lost.len() + restored.len();
            let list = |ids: &[u32]| ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            let _ = self.call_task(realm, "__canvas2dLoss", &[&list(&lost), &list(&restored)]);
        }
        if work > 0 {
            self.perform_microtask_checkpoint();
        }
        work
    }
}
