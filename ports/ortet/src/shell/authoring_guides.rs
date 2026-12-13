// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use document_session_api::{authoring_reads::AuthoringQuad, session_engine::HostTarget};
use netrender::{Scene, ScenePath};

use super::Ortet;

impl Ortet {
    pub(super) fn add_authoring_guides(&self, scene: &mut Scene) {
        let Some(point) = self.config.authoring_guide else {
            return;
        };
        let Some(reads) = self.session.authoring_reads() else {
            return;
        };
        if let Some(HostTarget::Node(node)) = reads.node_at_point(point) {
            for piece in reads.box_quads(node) {
                for (quad, color) in [
                    (piece.margin, [0.99, 0.55, 0.12, 0.95]),
                    (piece.border, [0.93, 0.80, 0.21, 0.95]),
                    (piece.padding, [0.13, 0.75, 0.40, 0.95]),
                    (piece.content, [0.20, 0.48, 0.99, 0.95]),
                ] {
                    if let Some(quad) = quad {
                        scene.push_shape_stroked(path(quad), color, 1.5);
                    }
                }
            }
        }
        if let Some(quad) = reads
            .text_position_at_point(point)
            .and_then(|position| reads.caret_quad(position))
        {
            scene.push_shape_stroked(path(quad), [0.91, 0.06, 0.56, 1.0], 1.5);
        }
    }
}

fn path([first, second, third, fourth]: AuthoringQuad) -> ScenePath {
    let mut path = ScenePath::with_capacity(5);
    path.move_to(first[0], first[1]);
    for [x, y] in [second, third, fourth] {
        path.line_to(x, y);
    }
    path.close();
    path
}
