// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_document_resources::{ResolvedStylesheet, StylesheetOwner};
use genet_livery::{DraftRefusal, prepare_stylesheet_draft};

use super::*;

impl LiveryCssom {
    /// The retained generation stamp for one author sheet.
    pub fn generation(&self, sheet: usize) -> Option<u64> {
        let state = self.state.borrow();
        let sheet = *state.document_sheets.get(sheet)?;
        state
            .styles
            .author_sheets()
            .get(sheet)
            .map(|sheet| sheet.generation())
    }

    /// The shared resource ledger for a live CSSOM installation. Static
    /// `install` sessions have no resource owner and return `None`.
    pub fn resource_set(&self) -> Option<ResolvedDocumentResources> {
        self.state
            .borrow()
            .live_sheets
            .as_ref()
            .map(|live| live.resources.clone())
    }
}

pub(crate) struct PreparedDraft {
    original: ResolvedStylesheet,
    sheets: Vec<ResolvedStylesheet>,
    index: usize,
}

impl PreparedDraft {
    pub(crate) fn inline_owner(&self) -> Option<NodeId> {
        (self.original.owner == StylesheetOwner::Inline).then_some(())?;
        self.original.owner_node.map(NodeId::from_raw)
    }
}

pub(super) struct DraftOverride {
    original: ResolvedStylesheet,
    draft: String,
}

impl DraftOverride {
    fn matches_identity(&self, sheet: &ResolvedStylesheet) -> bool {
        self.original.sheet_id == sheet.sheet_id
            && self.original.owner_node == sheet.owner_node
            && self.original.source_url == sheet.source_url
            && self.original.requested_url == sheet.requested_url
    }
}

pub(super) fn overlay_stylesheet_drafts(
    overrides: &mut Vec<DraftOverride>,
    resources: &mut ResolvedDocumentResources,
) {
    overrides.retain(|edited| {
        let Some(sheet) = resources
            .stylesheets
            .iter_mut()
            .find(|sheet| edited.matches_identity(sheet))
        else {
            return false;
        };
        if sheet.text != edited.original.text {
            return false;
        }
        sheet.text.clone_from(&edited.draft);
        true
    });
}

impl LiveryCssom {
    pub(crate) fn prepare_author_stylesheet(
        &self,
        host: &HostState,
        sheet_id: u64,
        owner_node: Option<u64>,
        text: &str,
    ) -> Result<Option<PreparedDraft>, DraftRefusal> {
        let mut state = self.state.borrow_mut();
        synchronize_live_styles(host, &mut state);
        let live = state
            .live_sheets
            .as_ref()
            .ok_or(DraftRefusal::MissingSheet)?;
        let Some((index, sheets)) =
            prepare_stylesheet_draft(&live.resources.stylesheets, sheet_id, owner_node, text)?
        else {
            return Ok(None);
        };
        Ok(Some(PreparedDraft {
            original: live.resources.stylesheets[index].clone(),
            sheets,
            index,
        }))
    }

    pub(crate) fn refresh_author_stylesheets(&self, host: &HostState) {
        synchronize_live_styles(host, &mut self.state.borrow_mut());
    }

    pub(crate) fn install_external_stylesheet_draft(
        &self,
        prepared: PreparedDraft,
    ) -> Result<(), DraftRefusal> {
        let mut state = self.state.borrow_mut();
        let live = state
            .live_sheets
            .as_mut()
            .ok_or(DraftRefusal::MissingSheet)?;
        if live.resources.stylesheets.get(prepared.index) != Some(&prepared.original) {
            return Err(DraftRefusal::MissingSheet);
        }
        let draft = prepared.sheets[prepared.index].text.clone();
        if let Some(edited) = live
            .draft_overrides
            .iter_mut()
            .find(|edited| edited.matches_identity(&prepared.original))
        {
            edited.draft = draft;
        } else {
            live.draft_overrides.push(DraftOverride {
                original: prepared.original,
                draft,
            });
        }
        live.resources.stylesheets = prepared.sheets;
        let resources = live.resources.clone();
        state.apply_resolved_author_sheets(&resources);
        Ok(())
    }
}

impl LiveryState {
    pub(super) fn apply_resolved_author_sheets(&mut self, resources: &ResolvedDocumentResources) {
        replace_resource_ledger(self, resources);
        self.styles.replace_author_sheets(&resources.stylesheets);
        self.styles
            .set_document_base_url(resources.document_url.as_deref());
        self.document_sheets = self.styles.document_sheet_indexes();
        self.session.invalidate();
        self.invalidate_frame();
    }
}
