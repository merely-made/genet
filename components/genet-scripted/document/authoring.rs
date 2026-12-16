// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{DraftRefusal, write_inline_stylesheet};
use genet_scripted_dom::source_reconcile::{
    Difference, ParsedRevision, PredictionMismatch, ReconcileReport, SourceReconciler,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;

use super::LiveryScriptedDocument;

impl<E: ScriptEngine> LiveryScriptedDocument<E> {
    pub fn observe_source_writes(&mut self, reconciler: &SourceReconciler) {
        reconciler.observe_live(&mut self.rt.host().borrow_mut().dom);
    }

    /// Inspect top-context DOM, styles and geometry from the last rendered frame.
    /// This read neither resolves styles nor computes a frame.
    pub fn with_retained_styled_frame_and_dom<R>(
        &self,
        read: impl FnOnce(
            &ScriptedDom,
            &genet_livery::StylePlane<NodeId>,
            &genet_livery::LiveryLayout<NodeId>,
            (f32, f32),
            (u32, u32),
        ) -> R,
    ) -> Option<R> {
        let host = self.rt.host().borrow();
        self.cssom
            .with_retained_styled_frame(|styles, fragments, scroll, viewport| {
                read(&host.dom, styles, fragments, scroll, viewport)
            })
    }

    pub fn reconcile_source_revision(
        &mut self,
        state: &mut SourceReconciler,
        candidate: ParsedRevision,
        prediction: Option<&[Difference]>,
        before_remove: impl FnMut(&mut ScriptedDom, genet_scripted_dom::NodeId),
        before_checkpoint: impl FnOnce(&ScriptedDom, &ReconcileReport),
    ) -> Result<ReconcileReport, PredictionMismatch> {
        let report = {
            let mut host = self.rt.host().borrow_mut();
            let report = state.apply(candidate, &mut host.dom, prediction, before_remove)?;
            host.markup
                .already_started
                .extend(report.inert_scripts.iter().copied());
            before_checkpoint(&host.dom, &report);
            report
        };
        self.finish_host_key();
        Ok(report)
    }

    pub fn event_registry(&self) -> std::rc::Rc<std::cell::RefCell<genet_events::Registry>> {
        self.rt.events()
    }

    pub fn install_authored_events(
        &mut self,
        invoker: Box<dyn genet_events::Invoker>,
        take_work: impl FnMut(u64) -> Vec<DeferredAuthoredDomWork> + 'static,
    ) {
        self.rt.set_foreign_invoker(Some(invoker));
        self.rt.set_foreign_work(take_work);
    }

    pub fn trace_authored_events(&mut self) -> genet_events::DispatchTrace {
        self.rt.trace_authoring_events()
    }

    pub fn with_authoring_geometry<R>(
        &self,
        read: impl FnOnce(genet_livery::authoring::AuthoringGeometry<'_, ScriptedDom>) -> R,
    ) -> Option<R> {
        self.with_dom(|dom| self.cssom.with_authoring_geometry(dom, read))
    }

    pub fn replace_author_stylesheet(
        &mut self,
        sheet_id: u64,
        owner_node: Option<u64>,
        text: &str,
    ) -> Result<bool, DraftRefusal> {
        let prepared = self.cssom.prepare_author_stylesheet(
            &self.rt.host().borrow(),
            sheet_id,
            owner_node,
            text,
        )?;
        let Some(prepared) = prepared else {
            return Ok(false);
        };
        if let Some(node) = prepared.inline_owner() {
            if !self.rt.host().borrow().dom.is_live(node) {
                return Err(DraftRefusal::MissingSheet);
            }
            self.mutate_authoring_dom(|dom| write_inline_stylesheet(dom, node, text));
            self.cssom
                .refresh_author_stylesheets(&self.rt.host().borrow());
        } else {
            self.cssom.install_external_stylesheet_draft(prepared)?;
        }
        Ok(true)
    }

    /// Apply a prepared engine edit to the live arena. This deliberately uses
    /// the arena's normal mutation journal and form-control state, not a new
    /// DOM built from serialization. The borrow ends before callbacks run.
    /// The caller prepares and validates its full edit before entering here.
    pub fn mutate_authoring_dom<R>(&mut self, apply: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        let applied = apply(&mut self.rt.host().borrow_mut().dom);
        self.finish_host_key();
        applied
    }

    pub fn finish_host_key(&mut self) {
        self.rt.finish_host_input();
        self.drain_validation_reports();
        self.flush_dom_capture();
    }
}

pub type DeferredAuthoredDomWork = Box<dyn FnOnce(&mut ScriptedDom)>;
