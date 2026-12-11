/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use crate::ast::{Expr, MAX_EXPR_DEPTH, MAX_EXPR_NODES};
use crate::error::{Error, ErrorKind};
use crate::span::Span;

#[derive(Clone, Copy, Default)]
pub(super) struct Usage {
    pub(super) nodes: usize,
    pub(super) depth: usize,
}

impl Usage {
    pub(super) fn combine(self, other: Self) -> Self {
        Self {
            nodes: self.nodes + other.nodes,
            depth: self.depth.max(other.depth),
        }
    }

    pub(super) fn parent(self) -> Self {
        Self {
            nodes: self.nodes + 1,
            depth: self.depth + 1,
        }
    }
}

pub(super) struct ParsedExpr {
    pub(super) node: Expr,
    pub(super) usage: Usage,
}

impl ParsedExpr {
    pub(super) fn leaf(node: Expr) -> Self {
        Self {
            node,
            usage: Usage { nodes: 1, depth: 1 },
        }
    }

    pub(super) fn checked(node: Expr, usage: Usage) -> Result<Self, Error> {
        if usage.depth > MAX_EXPR_DEPTH {
            return Err(expression_limit(
                node.span(),
                "nesting depth",
                MAX_EXPR_DEPTH,
            ));
        }
        if usage.nodes > MAX_EXPR_NODES {
            return Err(expression_limit(node.span(), "node count", MAX_EXPR_NODES));
        }
        Ok(Self { node, usage })
    }

    pub(super) fn span(&self) -> Span {
        self.node.span()
    }
}

pub(super) fn expression_limit(span: Span, resource: &'static str, limit: usize) -> Error {
    Error::new(ErrorKind::ExpressionLimit { resource, limit }, span)
}
