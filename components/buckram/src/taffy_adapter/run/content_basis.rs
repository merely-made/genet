use super::super::quirks::QuirksSpace;
use super::sizes::{AxisBasis, Extents, UsedEdges};
use super::*;
use crate::{LinePair, PerAxis};

pub(in crate::taffy_adapter) type AxisLimits = LinePair<Option<f32>>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::taffy_adapter) struct ContentBasis {
    pub(super) block: Option<f32>,
    pub(super) limits: PerAxis<AxisLimits>,
    pub(super) quirks: QuirksSpace,
}

impl From<Option<f32>> for ContentBasis {
    fn from(block: Option<f32>) -> Self {
        Self {
            block,
            ..Self::default()
        }
    }
}

fn limits_inside(extents: Extents, padding_border: f32) -> AxisLimits {
    let inside = |limit: f32| (limit - padding_border).max(0.0);
    extents.definite_limits().map(|limit| limit.map(inside))
}

impl AlgorithmRun<'_> {
    pub(super) fn content_basis(
        &self,
        id: AlgorithmNodeId,
        containing_block: Option<f32>,
        edges: &UsedEdges,
    ) -> ContentBasis {
        let node = &self.tree.nodes[id.index()];
        if node.block_style.anonymous || node.kind == AlgorithmKind::Leaf {
            return containing_block.into();
        }
        if !node.basis_use.content && !node.basis_use.block_limits {
            return ContentBasis::default();
        }
        let horizontal = !node.block_style.flow.is_horizontal();
        let axis = AxisBasis {
            horizontal,
            own: containing_block,
            cross: None,
            known_cross: None,
        };
        let extents = self.extents(id, axis, edges);
        let inside = edges.inside(horizontal);
        ContentBasis {
            block: extents.definite().map(|size| (size - inside).max(0.0)),
            limits: PerAxis::new(AxisLimits::default(), limits_inside(extents, inside)),
            quirks: self.quirks,
        }
    }

    pub(super) fn own_content_sizes(
        &mut self,
        id: AlgorithmNodeId,
        mut basis: ContentBasis,
        extents: &Extents,
    ) -> IntrinsicSizes {
        basis.limits.inline = limits_inside(*extents, extents.padding_border);
        self.content_sizes(id, basis).sizes
    }

    pub(super) fn used_basis(&self, id: AlgorithmNodeId, basis: ContentBasis) -> ContentBasis {
        let basis_use = self.tree.nodes[id.index()].basis_use;
        let block = basis.block.filter(|_| basis_use.content);
        let limits =
            |limits: AxisLimits, is_used| if is_used { limits } else { LinePair::default() };
        ContentBasis {
            block,
            quirks: basis.quirks,
            limits: PerAxis::new(
                limits(basis.limits.inline, basis_use.inline_limits),
                limits(
                    basis.limits.block,
                    basis_use.block_limits && block.is_none(),
                ),
            ),
        }
    }

    pub(super) fn with_limits<T>(
        &mut self,
        id: AlgorithmNodeId,
        limits: PerAxis<AxisLimits>,
        measure: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if limits == PerAxis::default() {
            return measure(self);
        }
        let node = &self.tree.nodes[id.index()];
        let flow = node.block_style.flow;
        let keeps_edges = node.block_style.box_sizing == BlockBoxSizing::BorderBox;
        let edges = self.used_edges(id, 0.0);
        let around = |horizontal| move |size: f32| size + edges.inside(horizontal);
        let across = !flow.is_horizontal();
        let node = &mut self.tree.nodes[id.index()];
        node.limits = PerAxis::new(
            limits.inline.map(|limit| limit.map(around(!across))),
            limits.block.map(|limit| limit.map(around(across))),
        );
        let kept = node.style.max_size;
        if let Some(most) = limits.block.end {
            let most = if keeps_edges {
                around(across)(most)
            } else {
                most
            };
            let most = taffy::LengthPercentageAuto::length(most);
            if across {
                node.style.max_size.width = most;
            } else {
                node.style.max_size.height = most;
            }
        }
        let measured = measure(self);
        let node = &mut self.tree.nodes[id.index()];
        node.style.max_size = kept;
        node.limits = PerAxis::default();
        measured
    }
}
