// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::ops::Range;

use crate::{Source, SourceFileKey, SourceRevision};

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
    HtmlTrivia,
    HtmlDoctype,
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

/// A parser adapter can lower into a mutable tree supplied by the caller.
/// The tree type belongs to the caller; this interface takes no Genet
/// dependency. `Dom` and `Node` may be bound by the same DOM trait upstream.
pub trait SourceAdapter<Dom, Node> {
    type Error;

    fn lower(
        &self,
        source: Source<'_>,
        into: &mut Dom,
    ) -> Result<SourceProjection<Node>, Self::Error>;
}

/// One script-free parse and lowering, with a single ordered piece ledger.
/// Multiple nodes may refer to one piece without duplicating source ranges.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceProjection<Node> {
    pub file: SourceFileKey,
    pub revision: SourceRevision,
    pub pieces: Vec<Piece>,
    pub nodes: Vec<NodeSource<Node>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeSource<Node> {
    pub node: Node,
    pub key: Option<AuthoredKey>,
    /// Indices into the parse's piece ledger, in the node's authored order.
    pub pieces: Vec<usize>,
}
