// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::authoring::AuthoringGeometry;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn with_authoring_geometry<R>(
        &self,
        read: impl FnOnce(AuthoringGeometry<'_, D>) -> R,
    ) -> Option<R> {
        let layout = self.layout.as_ref()?;
        let styles = self.sampled_paint_styles(layout);
        let active = self.sticky_layout_with_styles(layout, &styles);
        Some(read(AuthoringGeometry {
            dom: &self.dom,
            styles: &styles,
            layout: &active,
            element_scroll: &self.nested_scroll,
            scroll: self.scroll,
        }))
    }
}
