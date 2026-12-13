// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_document_resources::ResolvedStylesheet;
use layout_dom_api::{LayoutDomMut, NodeKind};
use livery::css_source::{DraftDiagnostic, stylesheet_draft_diagnostics};

use super::StyleSet;

impl StyleSet {
    /// Base for an element's inline `style` attribute and document images.
    /// Linked and imported rules retain their own final response URLs.
    pub fn set_document_base_url(&mut self, base_url: Option<&str>) {
        if self.document_base_url.as_deref() != base_url {
            self.document_base_url = base_url.map(str::to_owned);
            self.rebuild();
        }
    }

    pub fn document_base_url(&self) -> Option<&str> {
        self.document_base_url.as_deref()
    }

    pub fn resolved_author_sheets(&self) -> Vec<ResolvedStylesheet> {
        self.authors
            .iter()
            .map(|sheet| ResolvedStylesheet {
                sheet_id: sheet.sheet_id,
                owner: sheet.owner,
                owner_node: sheet.owner_node,
                source_url: sheet.source_url.clone(),
                requested_url: sheet.requested_url.clone(),
                content_type: sheet.content_type.clone(),
                media: sheet.media.clone(),
                imports: sheet.imports.clone(),
                import_parent: sheet.import_parent,
                text: sheet.authored_text.clone(),
                document_order: sheet.document_order,
            })
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DraftRefusal {
    MissingSheet,
    InvalidDraft(Vec<DraftDiagnostic>),
}

/// Prepare a replacement against one admitted sheet without touching a
/// live StyleSet or DOM. The stable resource graph and other sheets stay
/// owned by the calling session.
pub fn prepare_stylesheet_draft(
    sheets: &[ResolvedStylesheet],
    sheet_id: u64,
    owner_node: Option<u64>,
    text: &str,
) -> Result<Option<(usize, Vec<ResolvedStylesheet>)>, DraftRefusal> {
    let index = sheets
        .iter()
        .position(|sheet| sheet.sheet_id == sheet_id && sheet.owner_node == owner_node)
        .ok_or(DraftRefusal::MissingSheet)?;
    let previous = &sheets[index].text;
    if previous == text {
        return Ok(None);
    }
    let diagnostics = stylesheet_draft_diagnostics(previous, text);
    if !diagnostics.is_empty() {
        return Err(DraftRefusal::InvalidDraft(diagnostics));
    }
    let mut next = sheets.to_vec();
    next[index].text = text.to_owned();
    Ok(Some((index, next)))
}

/// Apply the inline sheet's DOM representation without removing the owning
/// node, existing text nodes, or their identity. A normal parser-created
/// `<style>` starts with one raw text node, but a live DOM can hold several.
pub fn write_inline_stylesheet<D: LayoutDomMut>(dom: &mut D, node: D::NodeId, text: &str) {
    let text_nodes: Vec<_> = dom
        .dom_children(node)
        .filter(|child| dom.kind(*child) == NodeKind::Text)
        .collect();
    if let Some((&first, later)) = text_nodes.split_first() {
        dom.set_text(first, text);
        for &node in later {
            dom.set_text(node, "");
        }
    } else if !text.is_empty() {
        let child = dom.create_text(text);
        dom.append_child(node, child);
    }
}
