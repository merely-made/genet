use taffy::{Cache, LayoutInput, LayoutOutput, Line, RunMode, SizingMode};

use super::quirks::QuirksSpace;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mode {
    sizing: SizingMode,
    margins_collapse: Line<bool>,
    parent_height: Option<u32>,
    quirks: QuirksSpace,
}

impl Mode {
    fn of(input: &LayoutInput, quirks: QuirksSpace) -> Self {
        Self {
            sizing: input.sizing_mode,
            margins_collapse: input.vertical_margins_are_collapsible,
            parent_height: input.parent_size.height.map(f32::to_bits),
            quirks,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct NodeCache {
    layout: Cache,
    layout_quirks: Option<QuirksSpace>,
    sizes: Vec<(Mode, Cache)>,
}

impl NodeCache {
    pub(super) const fn new() -> Self {
        Self {
            layout: Cache::new(),
            layout_quirks: None,
            sizes: Vec::new(),
        }
    }

    pub(super) fn get(&self, input: &LayoutInput, quirks: QuirksSpace) -> Option<LayoutOutput> {
        if input.run_mode != RunMode::ComputeSize {
            return (self.layout_quirks == Some(quirks))
                .then(|| self.layout.get(input))
                .flatten();
        }
        let mode = Mode::of(input, quirks);
        let (_, sizes) = self.sizes.iter().find(|(stored, _)| *stored == mode)?;
        sizes.get(input)
    }

    pub(super) fn store(&mut self, input: &LayoutInput, quirks: QuirksSpace, output: LayoutOutput) {
        if input.run_mode != RunMode::ComputeSize {
            self.layout_quirks = Some(quirks);
            self.layout.store(input, output);
            return;
        }
        let mode = Mode::of(input, quirks);
        let index = self
            .sizes
            .iter()
            .position(|(stored, _)| *stored == mode)
            .unwrap_or_else(|| {
                self.sizes.push((mode, Cache::new()));
                self.sizes.len() - 1
            });
        self.sizes[index].1.store(input, output);
    }

    pub(super) fn clear(&mut self) {
        self.layout.clear();
        self.layout_quirks = None;
        self.sizes.clear();
    }

    pub(super) fn forget_layout(&mut self) {
        self.layout.clear();
        self.layout_quirks = None;
    }
}

#[cfg(test)]
mod tests {
    use taffy::{Display, FlexDirection, Style};

    use super::super::*;
    use crate::BoxRatio;

    #[derive(Clone, Copy, Debug)]
    enum Layer {
        Row,
        Column,
        RowWithRatio,
        Block,
        ShrinkToFit,
        Grid,
    }

    fn wrap(
        tree: &mut AlgorithmTree<(), ()>,
        layer: Layer,
        child: AlgorithmNodeId,
    ) -> AlgorithmNodeId {
        let flex = |flex_direction| Style {
            display: Display::Flex,
            flex_direction,
            ..Style::default()
        };
        let mut style = BlockStyle {
            establishes_bfc: !matches!(layer, Layer::Block),
            shrink_to_fit: matches!(layer, Layer::ShrinkToFit),
            ..BlockStyle::default()
        };
        let (kind, backend) = match layer {
            Layer::Row => (AlgorithmKind::Flex, flex(FlexDirection::Row)),
            Layer::Column => (AlgorithmKind::Flex, flex(FlexDirection::Column)),
            Layer::RowWithRatio => {
                style.aspect_ratio = BoxRatio::new(2.0, style.box_sizing);
                (AlgorithmKind::Flex, flex(FlexDirection::Row))
            },
            Layer::Block | Layer::ShrinkToFit => (AlgorithmKind::Block, Style::default()),
            Layer::Grid => (AlgorithmKind::Grid, Style::default()),
        };
        tree.new_with_children_and_block_style(kind, style, backend, &[child], ())
    }

    fn leaf_measurements(depth: usize, layers: &[Layer]) -> usize {
        let mut tree = AlgorithmTree::<(), ()>::new();
        let mut node = tree.new_leaf_with_context_and_block_style(
            BlockStyle::anonymous(FlowAxes::HORIZONTAL_LTR, FlowAxes::HORIZONTAL_LTR),
            Style::default(),
            (),
            (),
        );
        for _ in 0..depth {
            for layer in layers {
                node = wrap(&mut tree, *layer, node);
            }
        }
        let mut measured = 0;
        let space = AlgorithmSize::new(
            AlgorithmAvailableSpace::Definite(800.0),
            AlgorithmAvailableSpace::Definite(600.0),
        );
        tree.compute_layout_with_measure(node, space, |known, _, _, _, _| {
            measured += 1;
            AlgorithmSize::new(known.width.unwrap_or(20.0), known.height.unwrap_or(10.0))
        });
        measured
    }

    #[test]
    fn nested_boxes_measure_their_leaf_a_fixed_number_of_times() {
        use Layer::{Block, Column, Grid, Row, RowWithRatio, ShrinkToFit};
        let nestings: [&[Layer]; 12] = [
            &[Row],
            &[Column],
            &[RowWithRatio],
            &[Block],
            &[ShrinkToFit],
            &[Grid],
            &[Row, Block],
            &[Column, Block],
            &[Row, Column],
            &[ShrinkToFit, Block, Row],
            &[Grid, Row],
            &[Grid, Block, Column],
        ];
        for layers in nestings {
            let shallow = leaf_measurements(4, layers);
            assert_eq!(leaf_measurements(12, layers), shallow, "{layers:?}");
        }
    }
}
