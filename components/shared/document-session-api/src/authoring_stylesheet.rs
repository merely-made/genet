// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

/// The same sheet identity and element custody under which resources were
/// admitted to the current live session.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AuthorStylesheetKey {
    pub sheet_id: u64,
    pub owner_node: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StylesheetDraftProblem {
    /// UTF-8 bytes in the draft text supplied to the engine.
    pub bytes: Range<usize>,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StylesheetEditRefusal {
    Unsupported,
    MissingSheet,
    InvalidDraft(Vec<StylesheetDraftProblem>),
}

pub trait AuthorStylesheetEditing {
    /// Change one admitted sheet in the running document. `Ok(false)` means
    /// the text was unchanged. Saving that text is the source owner's call.
    fn replace_author_stylesheet(
        &mut self,
        key: AuthorStylesheetKey,
        draft: &str,
    ) -> Result<bool, StylesheetEditRefusal>;
}
