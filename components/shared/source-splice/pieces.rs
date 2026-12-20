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
        tree_difference: Option<Box<str>>,
    },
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

pub trait SourceAdapter<Dom, Node> {
    type Error;

    fn lower(
        &self,
        source: Source<'_>,
        into: &mut Dom,
    ) -> Result<SourceProjection<Node>, Self::Error>;
}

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
    pub pieces: Vec<usize>,
}
