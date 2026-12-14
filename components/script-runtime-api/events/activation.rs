// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use genet_scripted_dom::activation::{Activation, Effect};

impl<'cx, E: ScriptEngine + 'cx> ScriptInvoker<'_, 'cx, E> {
    pub(super) fn begin_click(&mut self, target: TargetKey) -> bool {
        let TargetKey::Node(id) = target else {
            return false;
        };
        let Some((_, owner)) = current_host(self.cx).and_then(|host| owner_host(&host, id)) else {
            return false;
        };
        self.activation = owner.borrow_mut().dom.begin_activation(id);
        self.activation.is_some()
    }

    /// The walk retains the selected node, not an owner borrow. A listener may
    /// adopt, detach, disable or re-associate it. Return the event-producing
    /// part to the realm only after dispatchTo has cleared the click's path.
    pub(super) fn finish_click(
        &mut self,
        origin: TargetKey,
        selected: Option<TargetKey>,
        canceled: bool,
        host_link: bool,
    ) -> Result<String, E::Error> {
        let (TargetKey::Node(origin), Some(TargetKey::Node(id)), Some(token)) =
            (origin, selected, self.activation.take())
        else {
            return Ok(String::new());
        };
        let Some((from, owner)) = current_host(self.cx).and_then(|host| owner_host(&host, id))
        else {
            return Ok(String::new());
        };
        let effect = owner
            .borrow_mut()
            .dom
            .finish_activation(id, origin, token, canceled);
        let (op, node) = match effect {
            Effect::None => return Ok(String::new()),
            Effect::InputChange => ('i', id),
            Effect::Submit => ('s', id),
            Effect::Reset => ('r', id),
            Effect::Forward(node) => ('l', node),
            Effect::Toggle(node, true) => ('o', node),
            Effect::Toggle(node, false) => ('c', node),
            Effect::Navigate(url, name) => {
                // The embedder follows only the link selected by this walk.
                // Rewalking ancestors could activate both a label and a link.
                if host_link {
                    return Ok(format!("@{url}"));
                }
                let name = name.unwrap_or_else(|| {
                    crate::form_submission::fallback_target(&owner.borrow().dom)
                });
                if let Some(target) = crate::frames::navigation_target::<E>(self.cx, from, &name) {
                    crate::frames::navigate_context::<E>(self.cx, from, target, &url, false)?;
                }
                return Ok(String::new());
            },
        };
        Ok(format!("{op}n{}", node.raw()))
    }
}
