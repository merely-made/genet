use taffy::{Cache, LayoutInput, LayoutOutput, Line, RunMode, SizingMode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Mode {
    sizing: SizingMode,
    margins_collapse: Line<bool>,
}

impl From<&LayoutInput> for Mode {
    fn from(input: &LayoutInput) -> Self {
        Self {
            sizing: input.sizing_mode,
            margins_collapse: input.vertical_margins_are_collapsible,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct NodeCache {
    layout: Cache,
    sizes: Vec<(Mode, Cache)>,
}

impl NodeCache {
    pub(super) const fn new() -> Self {
        Self {
            layout: Cache::new(),
            sizes: Vec::new(),
        }
    }

    pub(super) fn get(&mut self, input: &LayoutInput) -> Option<LayoutOutput> {
        if input.run_mode != RunMode::ComputeSize {
            return self.layout.get(input);
        }
        let mode = Mode::from(input);
        let (_, sizes) = self.sizes.iter_mut().find(|(stored, _)| *stored == mode)?;
        sizes.get(input)
    }

    pub(super) fn store(&mut self, input: &LayoutInput, output: LayoutOutput) {
        if input.run_mode != RunMode::ComputeSize {
            self.layout.store(input, output);
            return;
        }
        let mode = Mode::from(input);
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
        self.sizes.clear();
    }
}

#[cfg(test)]
mod tests {
    use taffy::{Display, FlexDirection, Style};

    use super::super::*;

    fn leaf_measurements(depth: usize, direction: FlexDirection) -> usize {
        let mut tree = AlgorithmTree::<(), ()>::new();
        let mut node = tree.new_leaf_with_context_and_block_style(
            BlockStyle::anonymous(FlowAxes::HORIZONTAL_LTR, FlowAxes::HORIZONTAL_LTR),
            Style::default(),
            (),
            (),
        );
        for _ in 0..depth {
            let style = Style {
                display: Display::Flex,
                flex_direction: direction,
                ..Style::default()
            };
            node = tree.new_with_children(AlgorithmKind::Flex, style, &[node], ());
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
    fn nested_flex_boxes_measure_their_leaf_a_fixed_number_of_times() {
        for direction in [FlexDirection::Row, FlexDirection::Column] {
            let shallow = leaf_measurements(4, direction);
            assert_eq!(leaf_measurements(14, direction), shallow);
        }
    }
}
