// SPDX-License-Identifier: MPL-2.0

use super::*;
use genet_render_host::{RecoveryStatus, RecoverySubscription, SharedRenderCore};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

// The supplier's wake is Send + Sync. Only a numeric key crosses that
// boundary. DOM objects are looked up weakly on a fresh browser microtask.
thread_local! {
    static HOSTS: RefCell<BTreeMap<u64, Weak<RefCell<WebOrtet>>>> = const { RefCell::new(BTreeMap::new()) };
}
static NEXT_HOST: AtomicU64 = AtomicU64::new(1);

pub(super) struct Recovery {
    owner: Arc<SharedRenderCore>,
    subscription: RecoverySubscription,
    key: u64,
}

impl Recovery {
    #[cfg(feature = "browser-frame-fixture")]
    pub(super) fn generation(&self) -> Result<u64, JsValue> {
        self.owner
            .current()
            .map(|core| core.generation())
            .map_err(|s| JsValue::from_str(&format!("{s:?}")))
    }

    #[cfg(feature = "browser-frame-fixture")]
    pub(super) fn destroy_device(&self) -> Result<(), JsValue> {
        let core = self
            .owner
            .current()
            .map_err(|s| JsValue::from_str(&format!("{s:?}")))?;
        core.device().destroy();
        Ok(())
    }

    pub(super) fn new(core: &Arc<RenderCore>) -> Self {
        let owner = core.shared_recovery();
        let key = NEXT_HOST
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |key| {
                key.checked_add(1)
            })
            .expect("browser host identities exhausted");
        let subscription = owner.subscribe(Arc::new(move || {
            spawn_local(async move {
                let host = HOSTS.with(|hosts| hosts.borrow().get(&key).and_then(Weak::upgrade));
                if let Some(host) = host {
                    let mut state = host.borrow_mut();
                    if !state.disposed {
                        state.render();
                    }
                }
            })
        }));
        Self {
            owner,
            subscription,
            key,
        }
    }

    pub(super) fn attach(&self, host: Weak<RefCell<WebOrtet>>) {
        HOSTS.with(|hosts| hosts.borrow_mut().insert(self.key, host));
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        HOSTS.with(|hosts| hosts.borrow_mut().remove(&self.key));
    }
}

impl WebOrtet {
    pub(super) fn prepare_surface(&mut self) -> Result<Option<Arc<RenderCore>>, String> {
        let recovery = &self.recovery;
        match recovery.owner.current() {
            Ok(core) => {
                if self.surface.is_none() {
                    self.surface = Some(core.create_surface(
                        wgpu::SurfaceTarget::Canvas(self.canvas.clone()),
                        self.physical_width,
                        self.physical_height,
                    )?);
                    self.surface_resize_pending = false;
                }
                Ok(Some(core))
            },
            Err(RecoveryStatus::Waiting { loss, .. }) => {
                self.surface.take();
                recovery
                    .owner
                    .acknowledge_detached(&recovery.subscription, loss.generation);
                if let Ok(pending) = recovery.owner.begin_async_replacement() {
                    let clock = web_sys::window()
                        .and_then(|window| window.performance())
                        .ok_or_else(|| "browser recovery clock unavailable".to_owned())?;
                    let deadline = clock.now() + 5000.0;
                    let pending = pending.with_deadline(move || clock.now() >= deadline);
                    let expiry = pending.expiry();
                    let timer = gloo_timers::callback::Timeout::new(5000, move || {
                        let _ = expiry.expire();
                    });
                    spawn_local(async move {
                        let _ = pending.await;
                        drop(timer);
                    });
                }
                Ok(None)
            },
            Err(RecoveryStatus::Recovering { .. }) => Ok(None),
            Err(status) => Err(format!("browser device recovery: {status:?}")),
        }
    }
}
