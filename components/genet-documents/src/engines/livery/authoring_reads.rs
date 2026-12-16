// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use document_session_api::authoring_reads::{
    AuthoringQuad, AuthoringReads, BoxQuads, DomTextPosition,
};
use document_session_api::session_engine::HostTarget;
use document_session_api::source_revisions::*;
use genet_scripted_dom::NodeId;
use genet_scripted_dom::{
    ScriptedDom,
    source_reconcile::{
        Difference, ParsedRevision, PredictionMismatch, ReconcileReport, SourceReconciler,
    },
};
use layout_dom_api::{LayoutDom, NodeKind};

use super::LiveryDocumentSession;

impl SourceRevisionEditing for LiveryDocumentSession {
    fn source_revision(&self) -> MountedSourceRevision {
        self.source_mount
            .as_ref()
            .expect("opted-in source mount")
            .stamp
    }

    fn source_text_position(&self, position: DomTextPosition) -> Option<SourceTextPosition> {
        self.source_mount
            .as_ref()?
            .source_text_position(self.doc.dom(), position)
    }

    fn dom_text_position(
        &self,
        node: u64,
        position: &SourceTextPosition,
    ) -> Option<DomTextPosition> {
        self.source_mount
            .as_ref()?
            .dom_text_position(self.doc.dom(), node, position)
    }

    fn reconcile_source(
        &mut self,
        edit: DocumentSourceEdit<'_>,
        prediction: Option<&[SourceTreeChange]>,
        before_remove: &mut dyn FnMut(u64, &mut dyn SourceRemoval),
    ) -> Result<SourceEditReport, SourceEditRefusal> {
        use super::super::source_mount::invoke_before_remove;
        let source = self
            .source_mount
            .as_mut()
            .ok_or(SourceEditRefusal::StaleMount)?;
        let (candidate, resolution) = source.prepare(edit, prediction)?.split();
        let report = self
            .doc
            .mutate_dom(|dom| {
                source.state.apply(candidate, dom, None, |dom, node| {
                    invoke_before_remove(dom, node, before_remove)
                })
            })
            .0
            .map_err(|_| SourceEditRefusal::PredictionMismatch)?;
        let report_public = source.finish(resolution, &report);
        if !report.applied.is_empty() {
            self.reconcile_authored_callbacks(&report);
            self.refresh_reconciled_inline_sheets();
        }
        Ok(report_public)
    }
}

impl LiveryDocumentSession {
    pub fn reconcile_source_revision(
        &mut self,
        state: &mut SourceReconciler,
        candidate: ParsedRevision,
        prediction: Option<&[Difference]>,
        before_remove: impl FnMut(&mut ScriptedDom, NodeId),
    ) -> Result<ReconcileReport, PredictionMismatch> {
        let report = self
            .doc
            .mutate_dom(|dom| state.apply(candidate, dom, prediction, before_remove))
            .0?;
        if !report.applied.is_empty() {
            self.reconcile_authored_callbacks(&report);
            self.refresh_reconciled_inline_sheets();
        }
        Ok(report)
    }

    /// Resolve the direct text children used by the host's mutation instrument.
    pub fn first_text_children_with_id_prefix(&self, prefix: &str) -> Vec<u64> {
        let dom = self.doc.dom();
        let mut nodes = vec![dom.document()];
        let mut matches = Vec::new();
        while let Some(node) = nodes.pop() {
            let children: Vec<_> = dom.dom_children(node).collect();
            if dom.kind(node) == NodeKind::Element
                && dom.attributes(node).any(|attr| {
                    attr.name.ns.as_str().is_empty()
                        && attr.name.local.as_str() == "id"
                        && attr.value.starts_with(prefix)
                })
                && let Some(text) = children
                    .iter()
                    .find(|&&child| dom.kind(child) == NodeKind::Text)
            {
                matches.push(text.raw());
            }
            nodes.extend(children.into_iter().rev());
        }
        matches
    }
}

impl AuthoringReads for LiveryDocumentSession {
    fn node_at_point(&self, point: [f32; 2]) -> Option<HostTarget> {
        let node = self
            .doc
            .with_authoring_geometry(|frame| frame.node_at_point(point))??;
        Some(HostTarget::Node(node.raw()))
    }

    fn box_quads(&self, node: u64) -> Vec<BoxQuads> {
        self.doc
            .with_authoring_geometry(|frame| frame.box_quads(NodeId::from_raw(node)))
            .unwrap_or_default()
    }

    fn text_position_at_point(&self, point: [f32; 2]) -> Option<DomTextPosition> {
        let (node, byte) = self
            .doc
            .with_authoring_geometry(|frame| frame.text_position_at_point(point))??;
        Some(DomTextPosition {
            node: node.raw(),
            byte,
        })
    }

    fn caret_quad(&self, position: DomTextPosition) -> Option<AuthoringQuad> {
        self.doc.with_authoring_geometry(|frame| {
            frame.caret_quad(NodeId::from_raw(position.node), position.byte)
        })?
    }
}
