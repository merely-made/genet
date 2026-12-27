use super::*;

impl AlgorithmRun<'_> {
    pub(in crate::taffy_adapter) fn lay_out_root(
        &mut self,
        root: AlgorithmNodeId,
        available: taffy::Size<taffy::AvailableSpace>,
    ) {
        if self.tree.initial_containing_block.is_none() {
            let extent =
                |space: taffy::AvailableSpace| space.into_option().unwrap_or(f32::INFINITY);
            self.initial_containing_block = PhysicalSize {
                width: extent(available.width),
                height: extent(available.height),
            };
        }
        let node = &self.tree.nodes[root.index()];
        if node.kind != AlgorithmKind::Block {
            compute_root_layout(self, root.into_taffy(), available);
            return;
        }
        let flow = node.block_style.containing_flow;
        let area = PhysicalOptionalSize::from_available(available);
        let containing = logical_optional_size(flow, area).inline;
        let edges = self.used_edges(root, containing.unwrap_or(0.0));
        let within = |space: taffy::AvailableSpace, horizontal| match space {
            taffy::AvailableSpace::Definite(space) => {
                taffy::AvailableSpace::Definite((space - edges.outside(horizontal)).max(0.0))
            },
            space => space,
        };
        let output = self.compute_node(
            root,
            LayoutInput {
                run_mode: RunMode::PerformLayout,
                sizing_mode: SizingMode::InherentSize,
                axis: taffy::RequestedAxis::Both,
                known_dimensions: taffy::Size::NONE,
                known_dimensions_are_definite: DEFINITE,
                parent_size: area.into_taffy(),
                available_space: taffy::Size {
                    width: within(available.width, true),
                    height: within(available.height, false),
                },
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
        let mut margins = flow.logical_sides(edges.margins());
        if let Some(containing) = containing {
            let style = self.settled_style(root, area, &edges);
            let size = flow.logical_size(border_box_size(&output)).inline;
            let used = solve_inline_margins(style, containing, size);
            margins.inline_start = used.margin_start;
            margins.inline_end = used.margin_end;
        }
        let margin = flow.physical_sides(margins);
        let location = taffy::Point {
            x: margin.left,
            y: margin.top,
        };
        self.commit_root(root, &output, &edges, margin, location);
    }

    pub(in crate::taffy_adapter) fn lay_out_content(
        &mut self,
        root: AlgorithmNodeId,
        content: LogicalOptionalSize,
    ) {
        let style = self.tree.nodes[root.index()].block_style;
        let flow = style.flow;
        let is_turned = flow.is_horizontal() != style.containing_flow.is_horizontal();
        let across = if is_turned {
            content.block
        } else {
            content.inline
        };
        let edges = self.used_edges(root, across.unwrap_or(0.0));
        let inside = flow.logical_sides(edges.padding_border());
        let known = LogicalOptionalSize {
            inline: content
                .inline
                .map(|inline| inline + inside.inline_start + inside.inline_end),
            block: content
                .block
                .map(|block| block + inside.block_start + inside.block_end),
        };
        let containing = LogicalOptionalSize {
            inline: across,
            block: None,
        };
        let available = AlgorithmSize::new(
            known.inline.map_or(
                AlgorithmAvailableSpace::MaxContent,
                AlgorithmAvailableSpace::Definite,
            ),
            AlgorithmAvailableSpace::MaxContent,
        );
        let output = self.compute_node(
            root,
            LayoutInput {
                run_mode: RunMode::PerformLayout,
                sizing_mode: if known.inline.is_some() {
                    SizingMode::ContentSize
                } else {
                    SizingMode::InherentSize
                },
                axis: taffy::RequestedAxis::Both,
                known_dimensions: physical_optional_size(flow, known).into_taffy(),
                known_dimensions_are_definite: DEFINITE,
                parent_size: physical_optional_size(style.containing_flow, containing).into_taffy(),
                available_space: physical_available_size(flow, available),
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
        self.commit_root(root, &output, &edges, edges.margins(), taffy::Point::ZERO);
    }

    pub(in crate::taffy_adapter) fn finish(&mut self, root: AlgorithmNodeId) {
        round_layout(self, root.into_taffy());
        self.tree.keep_line_boxes_exact(root);
        self.tree.propagate_baselines_within(root);
    }

    fn commit_root(
        &mut self,
        root: AlgorithmNodeId,
        output: &LayoutOutput,
        edges: &sizes::UsedEdges,
        margin: PhysicalSides<f32>,
        location: taffy::Point<f32>,
    ) {
        let mut layout = Layout::with_order(0);
        layout.location = location;
        layout.static_location = location;
        layout.size = output.size;
        layout.padding = to_taffy_rect(edges.padding);
        layout.border = to_taffy_rect(edges.border);
        layout.margin = to_taffy_rect(margin);
        self.set_unrounded_layout(root.into_taffy(), &layout);
    }
}
