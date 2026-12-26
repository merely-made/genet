use std::sync::Arc;

use genet_document_resources::ResolvedStylesheet;
use layout_dom_api::LayoutDomMut;
use livery::css_source::{DraftDiagnostic, stylesheet_draft_diagnostics};

use super::StyleSet;

impl StyleSet {
    pub fn set_document_base_url(&mut self, base_url: Option<&str>) {
        if self.document_base_url.as_deref() != base_url {
            self.document_base_url = base_url.map(Arc::from);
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
                owner_version: sheet.owner_version,
                source_url: sheet.source_url().map(str::to_owned),
                requested_url: sheet.requested_url.clone(),
                content_type: sheet.content_type.clone(),
                media: sheet.media.clone(),
                imports: sheet.resolved_imports.clone(),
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

pub fn write_inline_stylesheet<D: LayoutDomMut>(dom: &mut D, node: D::NodeId, text: &str) {
    let text_nodes: Vec<_> = dom
        .dom_children(node)
        .filter(|child| dom.kind(*child).is_text())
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
