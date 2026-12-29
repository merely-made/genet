use super::*;
use crate::{BlockDimensions, FlowLengthAuto};

impl AlgorithmCore {
    pub fn set_positioned_inline_size(&mut self, id: AlgorithmNodeId, size: f32) {
        assert!(
            size.is_finite() && size >= 0.0,
            "a positioned formatting inline size must be finite and non-negative"
        );
        let horizontal = self.nodes[id.index()].block_style.flow.is_horizontal();
        self.set_size(id, horizontal, size);
    }

    pub fn set_positioned_block_size(&mut self, id: AlgorithmNodeId, size: f32) {
        assert!(
            size.is_finite() && size >= 0.0,
            "a positioned formatting block size must be finite and non-negative"
        );
        let horizontal = self.nodes[id.index()].block_style.flow.is_horizontal();
        self.set_size(id, !horizontal, size);
    }

    pub(super) fn set_size(&mut self, id: AlgorithmNodeId, horizontal: bool, size: f32) {
        let node = &mut self.nodes[id.index()];
        let length = BlockSizeValue::Length(FlowLength::px(size));
        let (style, lowered) = (&mut node.block_style, &mut node.style);
        let no_limit = taffy::LengthPercentageAuto::auto();
        if horizontal {
            style.size.width = length;
            style.min_size.width = BlockSizeValue::Auto;
            style.max_size.width = BlockSizeValue::None;
            lowered.size.width = taffy::Dimension::length(size);
            lowered.min_size.width = no_limit;
            lowered.max_size.width = no_limit;
        } else {
            style.size.height = length;
            style.min_size.height = BlockSizeValue::Auto;
            style.max_size.height = BlockSizeValue::None;
            lowered.size.height = taffy::Dimension::length(size);
            lowered.min_size.height = no_limit;
            lowered.max_size.height = no_limit;
        }
        node.cache.clear();
    }

    pub fn resolve_positioned_percentages(
        &mut self,
        id: AlgorithmNodeId,
        style: &BlockStyle,
        containing: PhysicalSize,
    ) {
        let basis = style.containing_flow.logical_size(containing).inline;
        self.set_padding(id, style.padding.map(|length| length.resolve(basis)));
        let node = &mut self.nodes[id.index()];
        let (own, lowered) = (&mut node.block_style, &mut node.style);
        own.margin = style.margin.map(|margin| {
            let resolved = margin.resolve(basis).map(FlowLength::px);
            resolved.map_or(FlowLengthAuto::Auto, FlowLengthAuto::Value)
        });
        lowered.margin = to_taffy_rect(style.margin).map(|margin| {
            let resolved = margin.resolve(basis);
            resolved.map_or_else(
                taffy::LengthPercentageAuto::auto,
                taffy::LengthPercentageAuto::length,
            )
        });
        let fixed = |sizes: BlockDimensions<BlockSizeValue>| {
            let fixed = |value: BlockSizeValue, basis: f32| match value {
                BlockSizeValue::Length(length) if length.has_percentage() => {
                    Some(length.resolve(basis))
                },
                _ => None,
            };
            BlockDimensions::new(
                fixed(sizes.width, containing.width),
                fixed(sizes.height, containing.height),
            )
        };
        let size = fixed(style.size);
        if let Some(width) = size.width {
            own.size.width = BlockSizeValue::Length(FlowLength::px(width));
            lowered.size.width = taffy::Dimension::length(width);
        }
        if let Some(height) = size.height {
            own.size.height = BlockSizeValue::Length(FlowLength::px(height));
            lowered.size.height = taffy::Dimension::length(height);
        }
        for (limit, own, lowered) in [
            (style.min_size, &mut own.min_size, &mut lowered.min_size),
            (style.max_size, &mut own.max_size, &mut lowered.max_size),
        ] {
            let limit = fixed(limit);
            if let Some(width) = limit.width {
                own.width = BlockSizeValue::Length(FlowLength::px(width));
                lowered.width = taffy::LengthPercentageAuto::length(width);
            }
            if let Some(height) = limit.height {
                own.height = BlockSizeValue::Length(FlowLength::px(height));
                lowered.height = taffy::LengthPercentageAuto::length(height);
            }
        }
    }

    pub fn clear_layout_around(&mut self, changed: &[AlgorithmNodeId]) {
        if changed.is_empty() && !self.needs_positioning_replay() {
            return;
        }
        if !self.positions_resolved && self.recording {
            let mut affected = std::collections::HashSet::new();
            let mut pending = changed.to_vec();
            while let Some(id) = pending.pop() {
                if affected.insert(id) {
                    pending.extend_from_slice(&self.nodes[id.index()].children);
                }
            }
            for &id in changed {
                let mut parent = self.nodes[id.index()].parent;
                while let Some(id) = parent {
                    if !affected.insert(id) {
                        break;
                    }
                    parent = self.nodes[id.index()].parent;
                }
            }
            for id in affected {
                let node = &mut self.nodes[id.index()];
                node.answers_before_positioning = Some(Box::new(std::mem::take(&mut node.log)));
            }
        }
        self.positions_resolved = true;
        for node in &mut self.nodes {
            node.cache.clear();
            node.content_sizes.clear();
            node.contributions.clear();
            node.log.clear();
            node.table_sizing = None;
            node.table_contribution = None;
            if let Some(stand_in) = &mut node.stand_in {
                stand_in.reset_layout();
            }
        }
    }
}
