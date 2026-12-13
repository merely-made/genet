// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::authoring::AuthoringGeometry;

use super::*;

impl LiveryCssom {
    pub(crate) fn with_authoring_geometry<R>(
        &self,
        dom: &ScriptedDom,
        read: impl FnOnce(AuthoringGeometry<'_, ScriptedDom>) -> R,
    ) -> Option<R> {
        let state = self.state.borrow();
        let frame = state.frame.as_ref()?;
        let (base, pending) = dom.pending_mutations();
        if frame.cursor != base.saturating_add(pending.len() as u64) {
            return None;
        }
        Some(read(AuthoringGeometry {
            dom,
            styles: &frame.styles,
            layout: &frame.fragments,
            element_scroll: &state.element_scroll,
            scroll: state.scroll,
        }))
    }
}
