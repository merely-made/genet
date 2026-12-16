// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_document_resources::ResolvedStylesheet;

use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn replace_resolved_author_sheets(&mut self, sheets: &[ResolvedStylesheet]) {
        self.style_set.replace_author_sheets(sheets);
        self.author_styles_changed();
    }

    pub(super) fn author_styles_changed(&mut self) {
        self.rebuild_font_resources();
        self.record_full_layout_damage(LayoutDamageKind::Stylesheet);
        self.retain_layout_identity();
    }

    /// CSSOM `insertRule` on one retained author sheet. The next frame
    /// restyles, relays out and repaints.
    pub fn insert_author_rule(
        &mut self,
        sheet: usize,
        rule: &str,
        index: usize,
    ) -> Result<usize, livery::stylesheet::RuleMutationError> {
        let inserted = self.style_set.insert_author_rule(sheet, rule, index)?;
        self.author_styles_changed();
        Ok(inserted)
    }

    /// CSSOM `deleteRule` on one retained author sheet.
    pub fn delete_author_rule(
        &mut self,
        sheet: usize,
        index: usize,
    ) -> Result<(), livery::stylesheet::RuleMutationError> {
        self.style_set.delete_author_rule(sheet, index)?;
        self.author_styles_changed();
        Ok(())
    }
}
