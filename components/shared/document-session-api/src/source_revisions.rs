// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

pub use source_splice::{Patch, PatchError, Source, SourceFileKey, SourceRevision, Splice};

/// The host offers source custody when it opens the document. The exact
/// file bytes are `SessionSpawnRequest::body_bytes` (or the UTF-8 body).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceDocumentRevision {
    pub file: SourceFileKey,
    pub revision: SourceRevision,
}

impl crate::SessionSpawnRequest {
    /// Carry the exact fetched bytes beside the decoded body. Call after
    /// `with_body`, which clears them so the two views stay coherent.
    pub fn with_body_bytes(mut self, bytes: Vec<u8>) -> Self {
        self.body_bytes = Some(bytes);
        self
    }

    pub fn with_source_revision(mut self, revision: SourceDocumentRevision) -> Self {
        self.source_revision = Some(revision);
        self
    }

    /// The exact bytes when carried, else the UTF-8 bytes of `body`, else none.
    pub fn body_bytes(&self) -> Option<&[u8]> {
        self.body_bytes
            .as_deref()
            .or_else(|| self.body.as_deref().map(str::as_bytes))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MountedSourceRevision {
    pub mount: u64,
    pub source: SourceDocumentRevision,
    /// A mount-local lease. Revisiting an older owner revision (for example
    /// undo) does not make an earlier edit's lease current again.
    pub sequence: u64,
}

/// Identity transported by the source owner, from the full opening-tag
/// extent in base coordinates to the same occurrence in candidate bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CarriedSourcePiece {
    pub base: Range<usize>,
    pub candidate: Range<usize>,
}

pub struct DocumentSourceEdit<'a> {
    pub expected: MountedSourceRevision,
    pub revision: SourceRevision,
    pub patch: &'a Patch,
    pub carried: &'a [CarriedSourcePiece],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceEditRefusal {
    StaleMount,
    StaleRevision,
    ReusedRevision,
    InvalidPieceTransport,
    UneditableEncodedSpan,
    Patch(PatchError),
    PredictionMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceTarget {
    Node(u64),
    Unmapped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceTreeChange {
    Remove(SourceTarget),
    Move {
        node: SourceTarget,
        parent: SourceTarget,
        before: Option<SourceTarget>,
    },
    Insert {
        parent: SourceTarget,
        before: Option<SourceTarget>,
        subtree: String,
    },
    Attribute {
        node: SourceTarget,
        namespace: String,
        prefix: Option<String>,
        name: String,
        value: Option<String>,
    },
    Text {
        node: SourceTarget,
        value: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceChangeSkip {
    ImpliedElement,
    Unmapped,
    ScriptMovedOrRemoved,
    ScriptChangedField,
    ScriptReplacedChildren,
    LiveTargetGone,
}

pub struct SourceEditReport {
    pub applied: Vec<SourceTreeChange>,
    pub skipped: Vec<(SourceTreeChange, SourceChangeSkip)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceTextPosition {
    pub revision: MountedSourceRevision,
    pub byte: usize,
    pub piece: Range<usize>,
    pub editable: bool,
}

/// Restricted access to move a live region out of a source-owned ancestor
/// immediately before removal. Both handles must belong to this mount.
pub trait SourceRemoval {
    fn park(&mut self, region: u64, destination: u64) -> bool;
}

pub trait SourceRevisionEditing {
    fn source_revision(&self) -> MountedSourceRevision;

    fn source_text_position(
        &self,
        position: crate::authoring_reads::DomTextPosition,
    ) -> Option<SourceTextPosition>;

    fn dom_text_position(
        &self,
        node: u64,
        position: &SourceTextPosition,
    ) -> Option<crate::authoring_reads::DomTextPosition>;

    fn reconcile_source(
        &mut self,
        edit: DocumentSourceEdit<'_>,
        prediction: Option<&[SourceTreeChange]>,
        before_remove: &mut dyn FnMut(u64, &mut dyn SourceRemoval),
    ) -> Result<SourceEditReport, SourceEditRefusal>;
}
