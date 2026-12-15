// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use script_engine_api::RealmId;

impl LiveryCssom {
    /// The slot is not available until paint. Resolve the same element
    /// through the parent's live style plane for pre-paint child script.
    pub(crate) fn child_device(
        realm: RealmId,
        host: &SharedHost,
        viewport: (f32, f32),
        parent: impl FnOnce(RealmId) -> Option<Self>,
    ) -> Device {
        let mut device = Device::screen(viewport.0.max(1.), viewport.1.max(1.));
        if let Some((id, owner_host, node)) = host.borrow().embedding_element(realm)
            && let Some(cssom) = parent(id)
        {
            let owner = owner_host.borrow();
            let mut state = cssom.state.borrow_mut();
            let viewport = (
                owner.viewport_size.0.max(1.) as u32,
                owner.viewport_size.1.max(1.) as u32,
            );
            if refresh_layout(&owner, &mut state, viewport).is_ok()
                && let Some((preferred, normal)) = state
                    .frame
                    .as_ref()
                    .and_then(|frame| frame.styles.frame_schemes(node))
            {
                device.set_preferred_color_scheme(preferred);
                device.set_normal_scheme(normal);
            }
        }
        device
    }

    pub(crate) fn apply_frame_slot(&self, slot: &genet_livery::FrameSlot) {
        let mut state = self.state.borrow_mut();
        if state.device.preferred_color_scheme() != slot.preferred_scheme
            || state.device.normal_scheme() != slot.normal_scheme
        {
            state
                .device
                .set_preferred_color_scheme(slot.preferred_scheme);
            state.device.set_normal_scheme(slot.normal_scheme);
            state.device_moved();
        }
    }

    /// A child is a separate document arena. Bind its own live stylesheet
    /// source before authored child script, including hosts using this CSSOM
    /// adapter directly rather than LiveryScriptedDocument's paint registry.
    pub(super) fn install_child_providers<E: ScriptEngine>(
        &self,
        runtime: &mut Runtime<E>,
        fetcher: Rc<dyn ResourceFetcher>,
        limits: ResourceLimits,
    ) {
        let registry = RefCell::new(std::collections::BTreeMap::from([(
            runtime.top_realm(),
            Rc::downgrade(&self.state),
        )]));
        let initialize = Rc::new(move |realm: RealmId, host: &SharedHost| {
            let (url, viewport) = {
                let h = host.borrow();
                (
                    h.document_base_url()
                        .unwrap_or_else(|| "about:blank".to_owned()),
                    h.viewport_size,
                )
            };
            let device = Self::child_device(realm, host, viewport, |id| {
                registry
                    .borrow()
                    .get(&id)?
                    .upgrade()
                    .map(|state| Self { state })
            });
            let cssom = Self::install_live_host_with_optional_sink(
                host,
                fetcher.clone(),
                url,
                limits,
                device,
                None,
            );
            let mut registry = registry.borrow_mut();
            registry.retain(|_, state| state.strong_count() > 0);
            registry.insert(realm, Rc::downgrade(&cssom.state));
        });
        let future = initialize.clone();
        runtime.set_child_host_initializer(move |realm, host| future(realm, host));
        // A host can install CSSOM after parsing a document which already has
        // children. Bind those arenas as well as future inserted frames.
        let mut parents = vec![runtime.top_realm()];
        while let Some(parent) = parents.pop() {
            let style = runtime
                .host_in_realm(parent)
                .ok()
                .and_then(|host| host.borrow().computed_style.clone());
            for (owner, realm) in runtime.frame_realms(parent) {
                if let Ok(host) = runtime.host_in_realm(realm) {
                    // Eager frame creation can precede installing this adapter.
                    // Resolve the existing child's viewport against its parent's
                    // newly installed provider before constructing its device.
                    let dimension = |name: &str, fallback: f32| {
                        style
                            .as_ref()
                            .and_then(|handler| handler.computed_value(owner, name))
                            .and_then(|value| {
                                value
                                    .trim()
                                    .strip_suffix("px")
                                    .and_then(|value| value.parse::<f32>().ok())
                            })
                            .filter(|value| value.is_finite() && *value >= 0.0)
                            .unwrap_or(fallback)
                    };
                    let viewport = host.borrow().viewport_size;
                    host.borrow_mut().viewport_size = (
                        dimension("width", viewport.0),
                        dimension("height", viewport.1),
                    );
                    initialize(realm, &host);
                }
                parents.push(realm);
            }
        }
    }
}
