// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use document_session_api::authoring_stylesheet::{
    AuthorStylesheetEditing, AuthorStylesheetKey, StylesheetEditRefusal,
};
use genet_livery::{prepare_stylesheet_draft, write_inline_stylesheet};

use super::*;

impl LiveryDocumentSession {
    pub(super) fn refresh_reconciled_inline_sheets(&mut self) {
        let mut sheets = self.doc.style_set().resolved_author_sheets();
        let mut changed = false;
        let direct: Vec<_> = sheets
            .iter()
            .filter(|sheet| sheet.owner == StylesheetOwner::Inline)
            .filter_map(|sheet| Some((sheet.sheet_id, sheet.owner_node?)))
            .collect();
        for (sheet_id, owner) in direct {
            let node = genet_scripted_dom::NodeId::from_raw(owner);
            let dom = self.doc.dom();
            if !dom.is_live(node) || dom.parent(node).is_none() {
                sheets.retain(|sheet| sheet.owner_node != Some(owner));
                self.resources
                    .stylesheets
                    .retain(|sheet| sheet.owner_node != Some(owner));
                changed = true;
                continue;
            }
            let text: String = dom
                .dom_children(node)
                .filter(|child| dom.kind(*child) == NodeKind::Text)
                .filter_map(|child| dom.text(child))
                .collect();
            if let Ok(Some((index, replacement))) =
                prepare_stylesheet_draft(&sheets, sheet_id, Some(owner), &text)
            {
                if let Some(sheet) = self
                    .resources
                    .stylesheets
                    .iter_mut()
                    .find(|sheet| sheet.sheet_id == sheet_id && sheet.owner_node == Some(owner))
                {
                    sheet.text = replacement[index].text.clone();
                }
                sheets = replacement;
                changed = true;
            }
        }
        if changed {
            self.doc.replace_resolved_author_sheets(&sheets);
        }
    }
}

impl AuthorStylesheetEditing for LiveryDocumentSession {
    fn replace_author_stylesheet(
        &mut self,
        key: AuthorStylesheetKey,
        draft: &str,
    ) -> Result<bool, StylesheetEditRefusal> {
        let sheets = self.doc.style_set().resolved_author_sheets();
        let Some((index, next)) =
            prepare_stylesheet_draft(&sheets, key.sheet_id, key.owner_node, draft)
                .map_err(super::super::stylesheet_refusal)?
        else {
            return Ok(false);
        };
        let changed = &next[index];
        if changed.owner == StylesheetOwner::Inline
            && let Some(raw) = changed.owner_node
        {
            let node = genet_scripted_dom::NodeId::from_raw(raw);
            if !self.doc.dom().is_live(node) {
                return Err(StylesheetEditRefusal::MissingSheet);
            }
            self.doc
                .mutate_dom(|dom| write_inline_stylesheet(dom, node, draft));
        }
        self.doc.replace_resolved_author_sheets(&next);
        if let Some(sheet) = self
            .resources
            .stylesheets
            .iter_mut()
            .find(|sheet| sheet.sheet_id == key.sheet_id && sheet.owner_node == key.owner_node)
        {
            sheet.text = changed.text.clone();
        }
        Ok(true)
    }
}
