// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

use document_session_api::{
    SessionSpawnRequest, authoring_reads::DomTextPosition, source_revisions::*,
};
use genet_scripted_dom::{
    NodeId, ScriptedDom,
    html_authoring::{
        HtmlElementOrigin, HtmlTextMap, HtmlTextSources, LiveHtmlSourceCapture,
        LiveHtmlSourceSnapshot, ScriptFreeHtml, parse_script_free_html,
    },
    html_encoding::HtmlDecodeOptions,
    html_source::{MappedHtmlDocument, decode_html_document_with_map},
    source_reconcile::{
        Difference, ParsedRevision, PieceIdentity, ReconcileReport, SkipReason, SourceReconciler,
    },
};
use layout_dom_api::{LayoutDom, LayoutDomMut, NodeKind};

pub(super) struct PendingSourceMount {
    revision: SourceDocumentRevision,
    bytes: Vec<u8>,
    content_type: Option<String>,
    options: HtmlDecodeOptions,
    decoded: Rc<MappedHtmlDocument>,
    dry: ScriptFreeHtml,
}

impl PendingSourceMount {
    pub fn new(request: &SessionSpawnRequest, options: HtmlDecodeOptions) -> Option<Self> {
        let revision = request.source_revision?;
        let bytes = request.body_bytes()?.to_vec();
        let content_type = if request.body_bytes.is_none() {
            Some("text/html; charset=utf-8".into())
        } else {
            request.content_type.clone()
        };
        let decoded = decode(&bytes, content_type.as_deref(), options);
        let dry = parse_script_free_html(decoded.clone());
        Some(Self {
            revision,
            bytes,
            content_type,
            options,
            decoded,
            dry,
        })
    }

    pub fn decoded(&self) -> &MappedHtmlDocument {
        &self.decoded
    }

    pub fn capture(&self) -> LiveHtmlSourceCapture {
        LiveHtmlSourceCapture::new(
            self.revision.file,
            self.decoded.clone(),
            self.dry.tokens.clone(),
        )
    }

    pub fn finish(
        mut self,
        live: &ScriptedDom,
        sources: Option<&LiveHtmlSourceSnapshot>,
    ) -> SourceMount {
        let previous = &self.dry.dom;
        let mut joined = HashMap::from([(previous.document(), live.document())]);
        if let Some(sources) = sources {
            let mut by_origin = HashMap::new();
            for (node, source) in sources.elements.iter() {
                if !live.is_live(node) {
                    continue;
                }
                if let Some(name) = live.element_name(node) {
                    by_origin
                        .entry((source.origin.clone(), name.clone()))
                        .and_modify(|candidate| *candidate = None)
                        .or_insert(Some(node));
                }
            }
            for (node, source) in self.dry.elements.iter() {
                if matches!(
                    source.origin,
                    HtmlElementOrigin::Token { .. }
                        | HtmlElementOrigin::Implied { at: Some(_), .. }
                ) && let Some(name) = previous.element_name(node)
                    && let Some(&Some(counterpart)) =
                        by_origin.get(&(source.origin.clone(), name.clone()))
                {
                    joined.insert(node, counterpart);
                }
            }
            let mut live_text = HashMap::new();
            for (node, span) in sources
                .text_sources
                .origins()
                .filter(|(node, _)| live.is_live(*node))
            {
                live_text
                    .entry(span)
                    .and_modify(|candidate| *candidate = None)
                    .or_insert(Some(node));
            }
            for (node, span) in self.dry.text_sources.origins() {
                if let Some(&Some(counterpart)) = live_text.get(&span) {
                    joined.insert(node, counterpart);
                }
            }
        }
        join_children(previous, live, &mut joined, sources.is_some());
        let text = std::mem::take(&mut self.dry.text_sources);
        let (previous, pieces, next_piece) = assign_pieces(self.dry, HashMap::new(), 0);
        let mut state = SourceReconciler::new(previous, joined);
        state.mark_initialized_drift(live);
        SourceMount {
            stamp: MountedSourceRevision {
                mount: u64::from(live.arena_id()),
                source: self.revision,
                sequence: 0,
            },
            bytes: self.bytes,
            content_type: self.content_type,
            options: self.options,
            text: MountedTextSources::new(self.decoded, text, &state),
            state,
            pieces,
            next_piece,
        }
    }
}

pub(super) struct SourceMount {
    pub stamp: MountedSourceRevision,
    pub state: SourceReconciler,
    bytes: Vec<u8>,
    content_type: Option<String>,
    options: HtmlDecodeOptions,
    text: MountedTextSources,
    pieces: HashMap<Range<usize>, PieceIdentity>,
    next_piece: u64,
}

pub(super) struct PreparedSourceEdit {
    pub candidate: ParsedRevision,
    resolution: SourceResolution,
}

pub(super) struct SourceResolution {
    revision: SourceRevision,
    bytes: Vec<u8>,
    decoded: Rc<MappedHtmlDocument>,
    text: HtmlTextSources,
    pieces: HashMap<Range<usize>, PieceIdentity>,
    next_piece: u64,
    translations: HashMap<NodeId, NodeId>,
}

impl PreparedSourceEdit {
    pub fn split(self) -> (ParsedRevision, SourceResolution) {
        (self.candidate, self.resolution)
    }
}

impl SourceMount {
    pub fn source_text_position(
        &self,
        dom: &ScriptedDom,
        position: DomTextPosition,
    ) -> Option<SourceTextPosition> {
        let mapped = self
            .text
            .map(dom, position.node)?
            .to_source(position.byte)?;
        Some(SourceTextPosition {
            revision: self.stamp,
            byte: mapped.byte,
            piece: mapped.piece,
            editable: mapped.editable,
        })
    }

    pub fn dom_text_position(
        &self,
        dom: &ScriptedDom,
        node: u64,
        position: &SourceTextPosition,
    ) -> Option<DomTextPosition> {
        (position.revision == self.stamp).then_some(())?;
        let byte = self.text.map(dom, node)?.to_dom(position.byte)?;
        Some(DomTextPosition { node, byte })
    }

    pub fn prepare(
        &self,
        edit: DocumentSourceEdit<'_>,
        prediction: Option<&[SourceTreeChange]>,
    ) -> Result<PreparedSourceEdit, SourceEditRefusal> {
        if edit.expected.mount != self.stamp.mount
            || edit.expected.source.file != self.stamp.source.file
        {
            return Err(SourceEditRefusal::StaleMount);
        }
        if edit.expected.source.revision != self.stamp.source.revision
            || edit.expected.sequence != self.stamp.sequence
        {
            return Err(SourceEditRefusal::StaleRevision);
        }
        if edit.revision == self.stamp.source.revision {
            return Err(SourceEditRefusal::ReusedRevision);
        }
        let source = Source {
            file: self.stamp.source.file,
            revision: self.stamp.source.revision,
            bytes: &self.bytes,
        };
        let applied = if prediction.is_some() {
            let base = &self.text.decoded;
            let applied = edit
                .patch
                .apply_with_boundaries(source, |byte| base.decoded_offset(byte).is_some())
                .map_err(SourceEditRefusal::Patch)?;
            for splice in &edit.patch.splices {
                let span = base
                    .decoded_offset(splice.bytes.start)
                    .zip(base.decoded_offset(splice.bytes.end))
                    .and_then(|(start, end)| base.original_range(start..end));
                if !span.is_some_and(|span| span.editable) {
                    return Err(SourceEditRefusal::UneditableEncodedSpan);
                }
            }
            applied
        } else {
            edit.patch.apply(source).map_err(SourceEditRefusal::Patch)?
        };
        let decoded = decode(applied.bytes(), self.content_type.as_deref(), self.options);
        let mut dry = parse_script_free_html(decoded.clone());
        let next_ranges: HashSet<_> = dry
            .elements
            .iter()
            .filter_map(|(_, element)| {
                let HtmlElementOrigin::Token { start } = &element.origin else {
                    return None;
                };
                Some(start.clone())
            })
            .collect();
        let mut old = HashSet::new();
        let mut transported = HashMap::new();
        for carried in edit.carried {
            let id = self
                .pieces
                .get(&carried.base)
                .copied()
                .ok_or(SourceEditRefusal::InvalidPieceTransport)?;
            if !next_ranges.contains(&carried.candidate)
                || !old.insert(id)
                || applied.translate_untouched_range(carried.base.clone())
                    != Some(carried.candidate.clone())
                || transported.insert(carried.candidate.clone(), id).is_some()
            {
                return Err(SourceEditRefusal::InvalidPieceTransport);
            }
        }
        let text = std::mem::take(&mut dry.text_sources);
        let (candidate, pieces, next_piece) = assign_pieces(dry, transported, self.next_piece);
        let translations = self.state.live_counterparts().clone();
        if prediction.is_some_and(|expected| {
            !self
                .state
                .differences(&candidate)
                .iter()
                .map(|operation| translate(operation, &translations))
                .eq(expected.iter().cloned())
        }) {
            return Err(SourceEditRefusal::PredictionMismatch);
        }
        Ok(PreparedSourceEdit {
            candidate,
            resolution: SourceResolution {
                revision: edit.revision,
                bytes: applied.into_bytes().into_owned(),
                decoded,
                text,
                pieces,
                next_piece,
                translations,
            },
        })
    }

    pub fn finish(
        &mut self,
        resolution: SourceResolution,
        report: &ReconcileReport,
    ) -> SourceEditReport {
        self.stamp.source.revision = resolution.revision;
        self.stamp.sequence += 1;
        self.bytes = resolution.bytes;
        self.text = MountedTextSources::new(resolution.decoded, resolution.text, &self.state);
        self.pieces = resolution.pieces;
        self.next_piece = resolution.next_piece;
        SourceEditReport {
            applied: report
                .applied
                .iter()
                .map(|op| translate(op, &resolution.translations))
                .collect(),
            skipped: report
                .skipped
                .iter()
                .map(|(op, reason)| (translate(op, &resolution.translations), skip(*reason)))
                .collect(),
        }
    }
}

struct MountedTextSources {
    decoded: Rc<MappedHtmlDocument>,
    sources: HtmlTextSources,
    by_live: HashMap<NodeId, NodeId>,
}

impl MountedTextSources {
    fn new(
        decoded: Rc<MappedHtmlDocument>,
        sources: HtmlTextSources,
        state: &SourceReconciler,
    ) -> Self {
        let by_live = sources
            .origins()
            .filter_map(|(parsed, _)| Some((*state.live_counterparts().get(&parsed)?, parsed)))
            .collect();
        Self {
            decoded,
            sources,
            by_live,
        }
    }

    fn map(&self, dom: &ScriptedDom, node: u64) -> Option<HtmlTextMap> {
        let node = NodeId::from_raw(node);
        let parsed = *self.by_live.get(&node)?;
        if !dom.is_live(node) || !dom.is_connected(node) {
            return None;
        }
        self.sources.map(&self.decoded, parsed, dom.text(node)?)
    }
}

fn decode(
    bytes: &[u8],
    content_type: Option<&str>,
    options: HtmlDecodeOptions,
) -> Rc<MappedHtmlDocument> {
    Rc::new(decode_html_document_with_map(bytes, content_type, options))
}

fn assign_pieces(
    dry: ScriptFreeHtml,
    mut pieces: HashMap<Range<usize>, PieceIdentity>,
    mut next: u64,
) -> (ParsedRevision, HashMap<Range<usize>, PieceIdentity>, u64) {
    for (_, element) in dry.elements.iter() {
        if let HtmlElementOrigin::Token { start } = &element.origin {
            pieces.entry(start.clone()).or_insert_with(|| {
                next += 1;
                PieceIdentity(next)
            });
        }
    }
    let revision = dry.into_reconcile_revision(|bytes| pieces.get(&bytes).copied());
    (revision, pieces, next)
}

fn join_children(
    previous: &ScriptedDom,
    live: &ScriptedDom,
    joined: &mut HashMap<NodeId, NodeId>,
    observed: bool,
) {
    let mut pending = vec![(previous.document(), live.document())];
    while let Some((source, target)) = pending.pop() {
        let branches = [
            (
                previous.template_contents(source),
                live.template_contents(target),
            ),
            (previous.shadow_root(source), live.shadow_root(target)),
        ];
        for (a, b) in branches {
            if let (Some(a), Some(b)) = (a, b) {
                joined.insert(a, b);
                pending.push((a, b));
            }
        }
        let old: Vec<_> = previous.dom_children(source).collect();
        let current: Vec<_> = live.dom_children(target).collect();
        let ordered = old.len() == current.len()
            && old.iter().zip(&current).all(|(&a, &b)| {
                previous.kind(a) == live.kind(b)
                    && previous.element_name(a) == live.element_name(b)
                    && (!observed || joined.get(&a).is_none_or(|&known| known == b))
            });
        for (&a, b) in old.iter().zip(
            current
                .iter()
                .copied()
                .map(Some)
                .chain(std::iter::repeat(None)),
        ) {
            let candidate = if let Some(&known) = joined.get(&a) {
                Some(known)
            } else if ordered && !observed {
                b
            } else {
                None
            };
            if let Some(candidate) = candidate {
                joined.insert(a, candidate);
                pending.push((a, candidate));
            }
        }
    }
}

fn translate(op: &Difference, live: &HashMap<NodeId, NodeId>) -> SourceTreeChange {
    let node = |id: NodeId| {
        live.get(&id).map_or(SourceTarget::Unmapped, |node| {
            SourceTarget::Node(node.raw())
        })
    };
    match op {
        Difference::Remove { previous } => SourceTreeChange::Remove(node(*previous)),
        Difference::Move {
            previous,
            parent,
            before,
        } => SourceTreeChange::Move {
            node: node(*previous),
            parent: node(*parent),
            before: before.map(node),
        },
        Difference::Insert {
            parent,
            before,
            source,
            ..
        } => SourceTreeChange::Insert {
            parent: node(*parent),
            before: before.map(node),
            subtree: source.clone(),
        },
        Difference::Attribute {
            previous,
            name,
            value,
        } => SourceTreeChange::Attribute {
            node: node(*previous),
            namespace: name.ns.to_string(),
            prefix: name.prefix.as_ref().map(ToString::to_string),
            name: name.local.to_string(),
            value: value.clone(),
        },
        Difference::Text { previous, value } => SourceTreeChange::Text {
            node: node(*previous),
            value: value.clone(),
        },
    }
}

fn skip(reason: SkipReason) -> SourceChangeSkip {
    match reason {
        SkipReason::ImpliedElement => SourceChangeSkip::ImpliedElement,
        SkipReason::Unmapped => SourceChangeSkip::Unmapped,
        SkipReason::ScriptMovedOrRemoved => SourceChangeSkip::ScriptMovedOrRemoved,
        SkipReason::ScriptChangedField => SourceChangeSkip::ScriptChangedField,
        SkipReason::ScriptReplacedChildren => SourceChangeSkip::ScriptReplacedChildren,
        SkipReason::LiveTargetGone => SourceChangeSkip::LiveTargetGone,
    }
}

pub(super) fn invoke_before_remove(
    dom: &mut ScriptedDom,
    node: NodeId,
    before_remove: &mut dyn FnMut(u64, &mut dyn SourceRemoval),
) {
    before_remove(node.raw(), &mut Removal { dom, node });
}

struct Removal<'a> {
    dom: &'a mut ScriptedDom,
    node: NodeId,
}

impl SourceRemoval for Removal<'_> {
    fn park(&mut self, region: u64, destination: u64) -> bool {
        let region = NodeId::from_raw(region);
        let destination = NodeId::from_raw(destination);
        if !self.dom.is_live(region)
            || !self.dom.is_live(destination)
            || !self.dom.is_connected(destination)
            || region == self.node
            || !inside(self.dom, region, self.node)
            || inside(self.dom, destination, self.node)
            || !matches!(
                self.dom.kind(destination),
                NodeKind::Element | NodeKind::ShadowRoot
            )
        {
            return false;
        }
        self.dom.move_before(destination, region, None);
        true
    }
}

fn inside(dom: &ScriptedDom, mut node: NodeId, ancestor: NodeId) -> bool {
    loop {
        if node == ancestor {
            return true;
        }
        let Some(parent) = dom.parent(node).or_else(|| dom.shadow_host(node)) else {
            return false;
        };
        node = parent;
    }
}
