// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use livery::values::NormalScheme;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    /// Set both schemes together. A cleared pair restores the configured device.
    pub fn set_page_defaults(&mut self, defaults: Option<crate::PageDefaults>) -> bool {
        if self.style_set.page_defaults == defaults {
            return false;
        }
        self.style_set.page_defaults = defaults;
        self.invalidate();
        true
    }

    pub fn page_defaults(&self) -> Option<crate::PageDefaults> {
        self.style_set.page_defaults
    }

    /// Eligibility for the configured pair. Disabled documents never probe the tree.
    pub fn page_is_unstyled(&self) -> bool {
        self.page_defaults().is_some() && self.with_current_styles(|plane| plane.page_is_unstyled())
    }

    pub(super) fn with_current_styles<T>(
        &self,
        read: impl FnOnce(&crate::StylePlane<D::NodeId>) -> T,
    ) -> T {
        let resolved;
        let container_resolved;
        let plane = match self
            .layout
            .as_ref()
            .filter(|_| !self.layout_dirty || self.page_defaults().is_none())
        {
            Some(layout) => &layout.styles,
            None => {
                resolved =
                    resolve_styles(&self.dom, &self.style_set, &self.device, &self.interactions);
                container_resolved = resolve_container_query_styles(
                    &self.dom,
                    &resolved,
                    &self.style_set,
                    &self.device,
                    &self.interactions,
                )
                .ok();
                container_resolved.as_ref().unwrap_or(&resolved)
            },
        };
        read(plane)
    }

    /// Refresh an embedded document before matching its media queries.
    pub fn apply_frame_slot(&mut self, slot: &crate::FrameSlot) {
        self.set_page_defaults(None);
        self.set_normal_scheme(slot.normal_scheme);
        self.set_preferred_color_scheme(slot.preferred_scheme);
    }

    pub fn preferred_color_scheme(&self) -> ColorScheme {
        self.device.preferred_color_scheme()
    }

    pub fn normal_scheme(&self) -> NormalScheme {
        self.device.normal_scheme()
    }

    pub fn set_normal_scheme(&mut self, scheme: NormalScheme) -> bool {
        if self.normal_scheme() == scheme {
            return false;
        }
        self.device.set_normal_scheme(scheme);
        self.invalidate();
        true
    }

    /// Set the host preference that media queries and an element's supported
    /// `color-scheme` list consult. A real change invalidates style, layout,
    /// and paint together; a repeated setting is intentionally a no-op.
    pub fn set_preferred_color_scheme(&mut self, scheme: ColorScheme) -> bool {
        if self.device.preferred_color_scheme() == scheme {
            return false;
        }
        self.device.set_preferred_color_scheme(scheme);
        self.invalidate();
        true
    }

    /// Paint the root's `Canvas` color under a canvas the page leaves
    /// transparent, as a browser does for a top-level document. Embedded
    /// surfaces such as host chrome keep the default transparent canvas.
    pub fn set_opaque_canvas(&mut self, opaque: bool) -> bool {
        if self.opaque_canvas == opaque {
            return false;
        }
        self.opaque_canvas = opaque;
        self.cached = None;
        true
    }

    /// Replace the host system palette. Palette values are consumed while
    /// styles compute, so this has the same full retained invalidation as a
    /// changed media preference.
    pub fn set_system_palette(&mut self, palette: SystemPalette) -> bool {
        if self.device.system_palette == palette {
            return false;
        }
        self.device.set_system_palette(palette);
        self.invalidate();
        true
    }
}
