// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use crate::session_engine::HostTarget;

/// Clockwise from the original top-left corner, in viewport CSS pixels.
pub type AuthoringQuad = [[f32; 2]; 4];

/// One fragment's box model. A plane crossing the projection horizon cannot
/// be represented by four finite projected corners and has no quad there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxQuads {
    pub margin: Option<AuthoringQuad>,
    pub border: Option<AuthoringQuad>,
    pub padding: Option<AuthoringQuad>,
    pub content: Option<AuthoringQuad>,
}

/// A UTF-8 byte boundary in the live DOM text, not its shaped string.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DomTextPosition {
    pub node: u64,
    pub byte: usize,
}

/// Queries against the current presented document. They do not select nodes,
/// mutate the document, produce new layout, or expose parsing internals.
pub trait AuthoringReads {
    fn node_at_point(&self, point: [f32; 2]) -> Option<HostTarget>;
    fn box_quads(&self, node: u64) -> Vec<BoxQuads>;
    fn text_position_at_point(&self, point: [f32; 2]) -> Option<DomTextPosition>;
    fn caret_quad(&self, position: DomTextPosition) -> Option<AuthoringQuad>;
}
