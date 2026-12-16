// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl HostState {
    /// The live child document's effective resource base for this iframe.
    /// The child host owns its URL, inherited about-document base, and first
    /// connected `<base>` element; callers must not reconstruct those facts
    /// from the container's `src` attribute.
    pub fn child_document_base_url(&self, container: NodeId) -> Option<String> {
        let agent = self.agent.upgrade()?;
        let child = {
            let agent = agent.borrow();
            let realm = agent.frames.records.iter().find_map(|(realm, record)| {
                if record.owner != container {
                    return None;
                }
                let parent = agent.hosts.get(&record.parent)?;
                (parent.borrow().dom.arena_id() == self.dom.arena_id()).then_some(*realm)
            })?;
            agent.hosts.get(&realm)?.clone()
        };
        let base = child.borrow().document_base_url();
        base
    }
}

impl HostState {
    /// Engine-side lookup for child providers before the first child script.
    /// Resolve the immediate owner from this arena's registered frame, not
    /// from a top-level node number (which can recur in another arena).
    pub fn embedding_element(&self, realm: RealmId) -> Option<(RealmId, SharedHost, NodeId)> {
        let agent = self.agent.upgrade()?;
        let agent = agent.borrow();
        let record = agent.frames.records.get(&realm)?;
        if agent.hosts.get(&realm)?.borrow().dom.arena_id() != self.dom.arena_id() {
            return None;
        }
        Some((
            record.parent,
            agent.hosts.get(&record.parent)?.clone(),
            record.owner,
        ))
    }
}
