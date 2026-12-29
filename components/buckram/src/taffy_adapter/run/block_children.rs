use super::block_margins::own_margins;
use super::sizes::{AxisBasis, Extents, NO_CONTENT, UsedEdges};
use super::*;

const MAX_ROUNDS: usize = 5;

#[derive(Clone, Copy)]
pub(super) struct ChildSpace {
    pub(super) flow: FlowAxes,
    pub(super) inline: Option<f32>,
    pub(super) block: Option<f32>,
    pub(super) quirks: super::super::quirks::QuirksSpace,
}

impl ChildSpace {
    fn quirks_for(self, flow: FlowAxes) -> super::super::quirks::QuirksSpace {
        if flow.is_horizontal() == self.flow.is_horizontal() {
            self.quirks
        } else {
            super::super::quirks::QuirksSpace::default()
        }
    }

    pub(super) fn physical(self) -> PhysicalOptionalSize {
        let size = LogicalOptionalSize {
            inline: self.inline,
            block: self.block,
        };
        physical_optional_size(self.flow, size)
    }
}

#[derive(Default)]
pub(super) struct Surroundings {
    pub(super) lines: Option<FloatLineConstraints>,
    pub(super) floats: Option<FloatContextState>,
}

pub(super) enum ChildInline {
    Itself(f32),
    Known(f32),
    Sized {
        extents: Extents,
        content: IntrinsicSizes,
        fills: bool,
    },
}

impl ChildInline {
    pub(super) fn border_box(&self, space: f32) -> f32 {
        match self {
            Self::Itself(size) | Self::Known(size) => *size,
            Self::Sized {
                extents,
                content,
                fills,
            } => {
                let room = (space - extents.padding_border).max(0.0);
                extents.stretched_to(space).used(room, *fills, *content)
            },
        }
    }

    pub(super) fn known(&self, size: f32) -> Option<f32> {
        (!matches!(self, Self::Itself(_))).then_some(size)
    }
}

pub(in crate::taffy_adapter) struct PlacedChild {
    pub(super) child: AlgorithmNodeId,
    pub(super) order: u32,
    pub(super) output: LayoutOutput,
    pub(super) edges: UsedEdges,
    pub(super) margin: PhysicalSides<f32>,
    pub(super) logical_rect: LogicalRect,
    pub(super) static_position: bool,
}

pub(super) struct BackendEdges {
    padding: taffy::Rect<taffy::LengthPercentage>,
    margin: taffy::Rect<taffy::LengthPercentageAuto>,
}

pub(super) struct BlockChild {
    pub(super) id: AlgorithmNodeId,
    pub(super) style: BlockStyle,
    edges: UsedEdges,
    pub(super) space: ChildSpace,
    inline: ChildInline,
}

impl BlockChild {
    pub(super) fn containing(&self) -> f32 {
        self.space.inline.unwrap_or(0.0)
    }

    fn size_in_flow(&self) -> f32 {
        let margins = self.edges.outside(self.space.flow.is_horizontal());
        self.inline.border_box(self.containing() - margins)
    }

    fn known(&self, size: f32) -> LogicalOptionalSize {
        LogicalOptionalSize {
            inline: self.inline.known(size),
            block: None,
        }
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn compute_child(
        &mut self,
        child: AlgorithmNodeId,
        space: ChildSpace,
        known: LogicalOptionalSize,
        around: Surroundings,
    ) -> LayoutOutput {
        let node = &mut self.tree.nodes[child.index()];
        let shaped = around.lines.is_some()
            || around.floats.is_some()
            || self.column_block_limit.is_some()
            || node.span_slice.previous.is_some();
        if std::mem::replace(&mut node.shaped_from_outside, shaped) || shaped {
            node.cache.forget_layout();
        }
        let node = &self.tree.nodes[child.index()];
        let kind = node.kind;
        let own_flow = node.block_style.flow;
        let containing = LogicalOptionalSize {
            inline: space.inline,
            block: space.block.filter(|_| node.basis_use.layout),
        };
        let available = AlgorithmSize::new(
            space.inline.map_or(
                AlgorithmAvailableSpace::MaxContent,
                AlgorithmAvailableSpace::Definite,
            ),
            AlgorithmAvailableSpace::MaxContent,
        );
        let mut input = LayoutInput {
            run_mode: RunMode::PerformLayout,
            sizing_mode: SizingMode::InherentSize,
            axis: taffy::RequestedAxis::Both,
            known_dimensions: physical_optional_size(space.flow, known).into_taffy(),
            known_dimensions_are_definite: DEFINITE,
            parent_size: physical_optional_size(space.flow, containing).into_taffy(),
            available_space: physical_available_size(space.flow, available),
            vertical_margins_are_collapsible: self.tree.open_sides_around(child),
        };
        let edges = self.used_edges(child, space.inline.unwrap_or(0.0));
        if matches!(kind, AlgorithmKind::Flex | AlgorithmKind::Grid)
            && own_flow.is_horizontal() != space.flow.is_horizontal()
        {
            let own = |known: &mut taffy::Size<Option<f32>>, size| {
                let own = if own_flow.is_horizontal() {
                    &mut known.width
                } else {
                    &mut known.height
                };
                own.get_or_insert_with(size);
            };
            let asked = input;
            own(&mut input.known_dimensions, || {
                self.own_inline_size(child, &asked, &edges, true)
            });
        }
        let vertical_edges = !space.flow.is_horizontal()
            && matches!(kind, AlgorithmKind::Flex | AlgorithmKind::Leaf);
        let authored = vertical_edges.then(|| self.settle_backend_edges(child, &edges));
        let lines = std::mem::replace(&mut self.line_constraints, around.lines);
        let floats = std::mem::replace(&mut self.nested_float_state, around.floats);
        let quirks = space.quirks_for(own_flow);
        let output = self.with_quirks(quirks, |run| run.compute_node(child, input));
        self.line_constraints = lines;
        self.nested_float_state = floats;
        if let Some(authored) = authored {
            self.set_backend_edges(child, authored);
        }
        output
    }

    pub(super) fn settle_backend_edges(
        &mut self,
        id: AlgorithmNodeId,
        edges: &UsedEdges,
    ) -> BackendEdges {
        let length = |margin: Option<f32>| {
            margin.map_or_else(
                taffy::LengthPercentageAuto::auto,
                taffy::LengthPercentageAuto::length,
            )
        };
        let used = BackendEdges {
            padding: to_taffy_rect(edges.padding).map(taffy::LengthPercentage::length),
            margin: to_taffy_rect(edges.margin).map(length),
        };
        self.set_backend_edges(id, used)
    }

    pub(super) fn set_backend_edges(
        &mut self,
        id: AlgorithmNodeId,
        edges: BackendEdges,
    ) -> BackendEdges {
        let style = &mut self.tree.nodes[id.index()].style;
        BackendEdges {
            padding: std::mem::replace(&mut style.padding, edges.padding),
            margin: std::mem::replace(&mut style.margin, edges.margin),
        }
    }

    pub(super) fn child_inline(
        &mut self,
        child: AlgorithmNodeId,
        space: ChildSpace,
        edges: &UsedEdges,
        in_line: bool,
    ) -> ChildInline {
        let quirks = space.quirks_for(self.tree.nodes[child.index()].block_style.flow);
        self.with_quirks(quirks, |run| {
            run.size_child_inline(child, space, edges, in_line)
        })
    }

    fn size_child_inline(
        &mut self,
        child: AlgorithmNodeId,
        space: ChildSpace,
        edges: &UsedEdges,
        in_line: bool,
    ) -> ChildInline {
        let node = &self.tree.nodes[child.index()];
        let style = node.block_style;
        let is_parallel = style.flow.is_horizontal() == space.flow.is_horizontal();
        if is_parallel {
            let remembered = node.table_wrapper_inline_size;
            let physical = physical_optional_size(
                space.flow,
                LogicalOptionalSize {
                    inline: space.inline,
                    block: space.block,
                },
            );
            if let Some(size) = self.table_inline_size(child, physical).or(remembered) {
                return ChildInline::Known(size);
            }
        }
        let node = &self.tree.nodes[child.index()];
        let horizontal = space.flow.is_horizontal();
        let fills_as_replaced =
            node.kind == AlgorithmKind::Leaf && style.replaced && style.stretches(horizontal);
        if self.tree.sizes_itself(child) && !fills_as_replaced {
            let known = LogicalOptionalSize {
                inline: None,
                block: None,
            };
            let output = self.compute_child(child, space, known, Surroundings::default());
            let size = space.flow.logical_size(border_box_size(&output));
            return ChildInline::Itself(size.inline);
        }
        let axis = AxisBasis {
            horizontal,
            own: space.inline,
            cross: space.block,
            known_cross: None,
        };
        let extents = self.extents(child, axis, edges);
        let fills = !in_line
            && !style.replaced
            && !style.shrink_to_fit
            && !style.justify_self.fits_content()
            && style.float == FloatSide::None
            && !style.is_out_of_flow();
        let content = if fills_as_replaced {
            let own = self.contribution(child, space.flow, space.block);
            let inside = |size: f32| (size - extents.padding_border).max(0.0);
            IntrinsicSizes {
                min_content: inside(own.min_content),
                max_content: inside(own.max_content),
            }
        } else if extents.follows_content(fills) {
            let basis = self.content_basis(child, space.block, edges);
            self.own_content_sizes(child, basis, &extents)
        } else {
            NO_CONTENT
        };
        ChildInline::Sized {
            extents,
            content,
            fills,
        }
    }

    pub(super) fn place_child(
        &mut self,
        context: &mut BlockFormattingContext,
        child: AlgorithmNodeId,
        order: u32,
        space: ChildSpace,
        spans_columns: bool,
    ) -> PlacedChild {
        let quirks = space.quirks_for(self.tree.nodes[child.index()].block_style.flow);
        self.with_quirks(quirks, |run| {
            run.place_scoped_child(context, child, order, space, spans_columns)
        })
    }

    fn place_scoped_child(
        &mut self,
        context: &mut BlockFormattingContext,
        child: AlgorithmNodeId,
        order: u32,
        space: ChildSpace,
        spans_columns: bool,
    ) -> PlacedChild {
        let containing = space.inline.unwrap_or(0.0);
        let edges = self.used_edges(child, containing);
        let mut style = self.settled_style(child, space.physical(), &edges);
        style.establishes_bfc |= spans_columns;
        let node = &self.tree.nodes[child.index()];
        let kind = node.kind;
        if kind == AlgorithmKind::Hidden {
            return PlacedChild {
                child,
                order,
                output: self.compute_node(child, LayoutInput::HIDDEN),
                edges,
                margin: PhysicalSides::splat(0.0),
                logical_rect: LogicalRect::default(),
                static_position: false,
            };
        }
        let has_lines = node.has_context && !style.replaced;
        if self.column_block_limit.is_some() {
            self.column_block_start +=
                context.hypothetical_in_flow_block_start(style, own_margins(style));
            if self.tree.nodes[child.index()].columns.is_some() {
                self.tree.nodes[child.index()].cache.clear();
            }
        }
        let inline = self.child_inline(child, space, &edges, false);
        let child = BlockChild {
            id: child,
            style,
            edges,
            space,
            inline,
        };
        let (output, placement, static_position) = if style.is_out_of_flow() {
            let size = child.size_in_flow();
            let known = child.known(size);
            let output = self.compute_child(child.id, space, known, Surroundings::default());
            let placement = static_placement(context, &child, border_box_size(&output));
            (output, placement, true)
        } else if style.float != FloatSide::None {
            let size = child.size_in_flow();
            let known = child.known(size);
            let output = self.compute_child(child.id, space, known, Surroundings::default());
            let placement = context.place_float(style, border_box_size(&output));
            (output, placement, false)
        } else if spans_columns {
            let size = child.size_in_flow();
            let known = child.known(size);
            let output = self.compute_child(child.id, space, known, Surroundings::default());
            let placement = context.place_in_flow_with_used_inline(
                style,
                border_box_size(&output),
                self.child_margin_state(child.id, style, &output),
                solve_inline_margins(style, containing, size),
            );
            (output, placement, false)
        } else if self.tree.avoids_floats(child.id) {
            let (output, placement) = self.place_avoiding_child(context, &child);
            (output, placement, false)
        } else if kind == AlgorithmKind::Block {
            let (output, placement) = self.place_sharing_child(context, &child);
            (output, placement, false)
        } else {
            let start = context.hypothetical_in_flow_block_start(style, own_margins(style));
            let around = Surroundings {
                lines: has_lines
                    .then(|| context.float_line_constraints(start))
                    .flatten(),
                floats: None,
            };
            let size = child.size_in_flow();
            let output = self.compute_child(child.id, space, child.known(size), around);
            let placement = context.place_in_flow_with_used_inline(
                style,
                border_box_size(&output),
                self.child_margin_state(child.id, style, &output),
                solve_inline_margins(style, containing, size),
            );
            (output, placement, false)
        };
        PlacedChild {
            child: child.id,
            order,
            output,
            margin: space.flow.physical_sides(LogicalSides {
                inline_start: placement.margin_inline_start,
                inline_end: placement.margin_inline_end,
                ..space.flow.logical_sides(child.edges.margins())
            }),
            edges: child.edges,
            logical_rect: placement.logical_rect,
            static_position,
        }
    }

    fn place_avoiding_child(
        &mut self,
        context: &mut BlockFormattingContext,
        child: &BlockChild,
    ) -> (LayoutOutput, crate::BlockPlacement) {
        let margins = own_margins(child.style);
        let mut from = context.hypothetical_in_flow_block_start(child.style, margins);
        let mut tallest = 0.0_f32;
        loop {
            let border_box = |space| child.inline.border_box(space);
            let place = context.place_beside_floats(child.style, from, tallest, border_box);
            let width = place.inline_size.border_box;
            let output = self.compute_child(
                child.id,
                child.space,
                child.known(width),
                Surroundings::default(),
            );
            let size = border_box_size(&output);
            let block = child.space.flow.logical_size(size).block;
            let settled = context.place_beside_floats(
                child.style,
                place.block_start,
                block.max(tallest),
                border_box,
            );
            if settled.block_start == place.block_start
                && (settled.inline_size.border_box - width).abs() <= 0.01
            {
                let placement =
                    context.place_float_avoiding_in_flow(child.style, size, margins, settled);
                return (output, placement);
            }
            from = place.block_start;
            if block <= tallest {
                let placement =
                    context.place_float_avoiding_in_flow(child.style, size, margins, place);
                return (output, placement);
            }
            tallest = block;
        }
    }

    fn place_sharing_child(
        &mut self,
        context: &mut BlockFormattingContext,
        child: &BlockChild,
    ) -> (LayoutOutput, crate::BlockPlacement) {
        let style = child.style;
        let size = child.size_in_flow();
        let used = solve_inline_margins(style, child.containing(), size);
        let pulls_up = self.tree.nodes[child.id.index()].pulls_up;
        let sharing = SharingChild::new(style, used, pulls_up);
        let mut margins = self.predicted_margins(context, child);
        let mut laid_out: Option<(LayoutOutput, Option<FloatContextState>)> = None;
        for _ in 0..MAX_ROUNDS {
            let floats = context.floats_for(&sharing, margins);
            if laid_out.as_ref().is_some_and(|(_, known)| *known == floats) {
                break;
            }
            let around = Surroundings {
                lines: None,
                floats: floats.clone(),
            };
            let output = self.compute_child(child.id, child.space, child.known(size), around);
            margins = self.child_margin_state(child.id, style, &output);
            laid_out = Some((output, floats));
        }
        let (output, _) = laid_out.expect("a block child is laid out at least once");
        let floats = self.tree.nodes[child.id.index()]
            .exported_float_state
            .clone();
        let placement = context.place_sharing(&sharing, border_box_size(&output), margins, floats);
        (output, placement)
    }
}

fn static_placement(
    context: &BlockFormattingContext,
    child: &BlockChild,
    size: PhysicalSize,
) -> crate::BlockPlacement {
    let flow = child.space.flow;
    let margins = flow.logical_sides(child.edges.margins());
    let size = flow.logical_size(size);
    let logical_rect = LogicalRect {
        inline_start: margins.inline_start,
        block_start: context.next_block_start() + margins.block_start,
        inline_size: size.inline,
        block_size: size.block,
    };
    crate::BlockPlacement {
        logical_rect,
        rect: PhysicalRect::default(),
        margin_inline_start: margins.inline_start,
        margin_inline_end: margins.inline_end,
    }
}
