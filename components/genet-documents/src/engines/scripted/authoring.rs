// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use document_session_api::authoring_reads::{
    AuthoringQuad, AuthoringReads, BoxQuads, DomTextPosition,
};
use document_session_api::authoring_stylesheet::{
    AuthorStylesheetEditing, AuthorStylesheetKey, StylesheetEditRefusal,
};
use document_session_api::session_engine::{HostMutation, HostMutationReport};
use document_session_api::source_revisions::*;
use genet_scripted_dom::NodeId;
use genet_scripted_dom::{
    ScriptedDom,
    html_authoring::LiveHtmlSourceCapture,
    source_reconcile::{
        Difference, ParsedRevision, PredictionMismatch, ReconcileReport, SourceReconciler,
    },
};

use super::super::host_mutations::MutationPlan;
use super::super::source_mount::{PendingSourceMount, SourceMount};
use super::*;

pub(super) struct ScriptedSourceMount {
    pending: PendingSourceMount,
    capture: LiveHtmlSourceCapture,
}

impl ScriptedSourceMount {
    pub fn new(
        request: &SessionSpawnRequest,
        options: &mut genet_scripted::ScriptedDocumentOptions,
    ) -> Option<Self> {
        let pending = PendingSourceMount::new(request, Default::default())?;
        let capture = pending.capture();
        options.source_capture = Some(capture.clone());
        Some(Self { pending, capture })
    }

    pub fn body(&self) -> &str {
        &self.pending.decoded().document().source
    }

    pub fn finish<E: script_engine_api::ScriptEngine>(
        self,
        doc: &mut genet_scripted::LiveryScriptedDocument<E>,
    ) -> SourceMount {
        let mounted = doc.with_dom(|dom| self.pending.finish(dom, Some(&self.capture.snapshot())));
        doc.observe_source_writes(&mounted.state);
        mounted
    }
}

impl<E: script_engine_api::ScriptEngine> SourceRevisionEditing for ScriptedDocumentSession<E> {
    fn source_revision(&self) -> MountedSourceRevision {
        self.source_mount
            .as_ref()
            .expect("opted-in source mount")
            .stamp
    }

    fn source_text_position(&self, position: DomTextPosition) -> Option<SourceTextPosition> {
        let source = self.source_mount.as_ref()?;
        self.doc
            .with_dom(|dom| source.source_text_position(dom, position))
    }

    fn dom_text_position(
        &self,
        node: u64,
        position: &SourceTextPosition,
    ) -> Option<DomTextPosition> {
        let source = self.source_mount.as_ref()?;
        self.doc
            .with_dom(|dom| source.dom_text_position(dom, node, position))
    }

    fn reconcile_source(
        &mut self,
        edit: DocumentSourceEdit<'_>,
        prediction: Option<&[SourceTreeChange]>,
        before_remove: &mut dyn FnMut(u64, &mut dyn SourceRemoval),
    ) -> Result<SourceEditReport, SourceEditRefusal> {
        use super::super::source_mount::invoke_before_remove;
        if !self.has_current_source_mount() {
            return Err(SourceEditRefusal::StaleMount);
        }
        let source = self
            .source_mount
            .as_mut()
            .ok_or(SourceEditRefusal::StaleMount)?;
        let (candidate, resolution) = source.prepare(edit, prediction)?.split();
        let events = self.authored_events.as_ref();
        let registry = self.doc.event_registry();
        let report = self
            .doc
            .reconcile_source_revision(
                &mut source.state,
                candidate,
                None,
                |dom, node| invoke_before_remove(dom, node, before_remove),
                |dom, report| refresh_callbacks(events, &registry, dom, report),
            )
            .map_err(|_| SourceEditRefusal::PredictionMismatch)?;
        Ok(source.finish(resolution, &report))
    }
}

fn refresh_callbacks(
    events: Option<&super::authored_events::BindingsHandle>,
    registry: &std::cell::RefCell<genet_events::Registry>,
    dom: &ScriptedDom,
    report: &ReconcileReport,
) {
    if let Some(events) = events {
        events
            .borrow_mut()
            .reconcile_callbacks(dom, report, &mut registry.borrow_mut());
    }
}

impl<E: script_engine_api::ScriptEngine> ScriptedDocumentSession<E> {
    pub fn new_at(
        doc: genet_scripted::LiveryScriptedDocument<E>,
        address: impl Into<String>,
    ) -> Self {
        Self {
            doc,
            address: address.into(),
            authored_events: None,
            source_mount: None,
            pressed_target: None,
            pointer_active: false,
            pending_key_text: None,
            collection_stats: (0, 0),
            external_textures: Vec::new(),
            a11y_revision: std::cell::Cell::new(0),
            a11y_cache: std::cell::RefCell::new(None),
            validation_alert_id: std::cell::Cell::new(None),
        }
    }

    pub(super) fn has_current_source_mount(&self) -> bool {
        self.source_mount.as_ref().is_some_and(|source| {
            self.doc
                .with_dom(|dom| u64::from(dom.arena_id()) == source.stamp.mount)
        })
    }

    pub fn reconcile_source_revision(
        &mut self,
        state: &mut SourceReconciler,
        candidate: ParsedRevision,
        prediction: Option<&[Difference]>,
        before_remove: impl FnMut(&mut ScriptedDom, NodeId),
    ) -> Result<ReconcileReport, PredictionMismatch> {
        let events = self.authored_events.as_ref();
        let registry = self.doc.event_registry();
        self.doc.reconcile_source_revision(
            state,
            candidate,
            prediction,
            before_remove,
            |dom, report| {
                if let Some(events) = events {
                    events.borrow_mut().reconcile_callbacks(
                        dom,
                        report,
                        &mut registry.borrow_mut(),
                    );
                }
            },
        )
    }

    pub(super) fn apply_live_mutation_batch(
        &mut self,
        mutations: &[HostMutation],
    ) -> HostMutationReport {
        let plan = self
            .doc
            .with_dom(|dom| MutationPlan::resolve(dom, mutations));
        if let Some(report) = plan.empty_report() {
            return report;
        }
        self.doc.mutate_authoring_dom(|dom| plan.apply(dom))
    }

    pub(super) fn frame_with_authoring(&mut self, width: u32, height: u32) -> Scene {
        let frame = self.doc.frame_with_external_textures(width, height);
        self.external_textures = frame
            .external_textures
            .into_iter()
            .map(|draw| document_session_api::SessionExternalTextureDraw {
                texture_key: draw.texture_key,
                dest_rect: draw.dest_rect,
                opacity: draw.opacity,
                scene_op_boundary: draw.scene_op_boundary,
            })
            .collect();
        frame.scene
    }
}

impl<E: script_engine_api::ScriptEngine> AuthorStylesheetEditing for ScriptedDocumentSession<E> {
    fn replace_author_stylesheet(
        &mut self,
        key: AuthorStylesheetKey,
        draft: &str,
    ) -> Result<bool, StylesheetEditRefusal> {
        self.doc
            .replace_author_stylesheet(key.sheet_id, key.owner_node, draft)
            .map_err(super::super::stylesheet_refusal)
    }
}

impl<E: script_engine_api::ScriptEngine> AuthoringReads for ScriptedDocumentSession<E> {
    fn node_at_point(
        &self,
        point: [f32; 2],
    ) -> Option<document_session_api::session_engine::HostTarget> {
        let node = self
            .doc
            .with_authoring_geometry(|frame| frame.node_at_point(point))??;
        Some(document_session_api::session_engine::HostTarget::Node(
            node.raw(),
        ))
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
