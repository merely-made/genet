// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

use crate::{SourceFileKey, SourceRevision};

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AuthoredKey(pub Box<str>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quote {
    Single,
    Double,
    Unquoted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PieceRole {
    HtmlStartTagName,
    HtmlEndTagName,
    HtmlAttrName,
    HtmlAttrValue { quote: Quote },
    HtmlText,
    HtmlCharRef,
    HtmlComment,
    HtmlRawText,
    CssPrelude,
    CssDeclName,
    CssDeclValue,
    CssPriority,
    ScriptBody,
    DjotBlock,
    DjotInline,
    DjotAttr,
    DjotPrefix,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PieceOrigin {
    Source {
        bytes: Range<usize>,
        /// Omitted when the tokenizer's value reached the tree unchanged.
        tree_difference: Option<Box<str>>,
    },
    /// For example, the live parser diverged from the script-free parse.
    Unmapped { reason: Box<str> },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Piece {
    pub file: SourceFileKey,
    pub role: PieceRole,
    pub origin: PieceOrigin,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceAddress {
    pub revision: SourceRevision,
    pub object: AuthoredKey,
    pub pieces: Vec<Piece>,
}
