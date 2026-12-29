use super::block_columns::ColumnFrame;
use super::sizes::{AxisBasis, Extents, NO_CONTENT, UsedEdges};
use super::*;

struct BlockFrame {
    id: AlgorithmNodeId,
    style: BlockStyle,
    edges: UsedEdges,
    extents: Extents,
    limits: Option<(Extents, Option<f32>)>,
    inline: f32,
    block: Option<f32>,
    percentage_block: Option<f32>,
    is_layout_root: bool,
}

impl AlgorithmRun<'_> {
    pub(super) fn compute_block(
        &mut self,
        id: AlgorithmNodeId,
        inputs: LayoutInput,
    ) -> LayoutOutput {
        let node = &self.tree.nodes[id.index()];
        let authored = node.block_style;
        let table_inline = node.table_wrapper_inline_size;
        let parent = node.parent.map(|parent| &self.tree.nodes[parent.index()]);
        let is_layout_root = parent.is_none();
        let in_blocks = !authored.is_out_of_flow()
            && parent.is_none_or(|parent| parent.kind == AlgorithmKind::Block);
        let spans = node.spans_columns && parent.is_some_and(|parent| parent.columns.is_some());
        let flow = authored.flow;
        let horizontal = flow.is_horizontal();
        let parent_size = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        let table_inline = self.table_inline_size(id, parent_size).or(table_inline);
        let containing = logical_optional_size(authored.containing_flow, parent_size);
        let edges = self.used_edges(id, containing.inline.unwrap_or(0.0));
        let known = PhysicalOptionalSize::from_taffy(inputs.known_dimensions);
        let known = logical_optional_size(flow, known);
        let inline = match table_inline.or(known.inline) {
            Some(inline) => inline,
            None => self.own_inline_size(id, &inputs, &edges, in_blocks),
        };
        if inputs.run_mode == RunMode::ComputeSize {
            if known.block.is_some() || inputs.axis == inline_axis(flow) {
                let block = known.block.unwrap_or(0.0);
                return outer_size(flow, LogicalSize { inline, block });
            }
            self.mark_layouts_stale(id);
        }

        let own = logical_optional_size(flow, parent_size);
        let decoration = edges.inside(!horizontal);
        let axis = AxisBasis {
            horizontal: !horizontal,
            own: own.block,
            cross: own.inline,
            known_cross: Some(inline),
        };
        let extents = self.asked_extents(id, axis, &edges, &inputs);
        let limits = known
            .block
            .filter(|_| is_content_sizing_mode(inputs.sizing_mode))
            .map(|_| self.extents(id, axis, &edges))
            .filter(|limits| limits.limits_follow_content())
            .map(|limits| {
                let children = &self.tree.nodes[id.index()].children;
                let follows_size = children
                    .iter()
                    .any(|child| self.tree.nodes[child.index()].basis_use.layout);
                let content = follows_size.then(|| {
                    let size = self.content_block_size(id, Some(inline), None, parent_size);
                    (size - decoration).max(0.0)
                });
                (limits, content)
            });
        let transferred = extents.definite_transferred();
        let percentage_block = if authored.anonymous {
            own.block
        } else {
            let size = known.block.filter(|size| {
                known_block_is_definite(flow, &inputs) || is_by_ratio(*size, transferred)
            });
            let size = size.or_else(|| extents.percentage_basis());
            size.map(|size| (size - decoration).max(0.0))
        };
        let block = known.block.or(extents.definite());
        let mut style = self.settled_style(id, parent_size, &edges);
        style.establishes_bfc |= spans || !in_blocks;
        if let (None, Some(size)) = (block, transferred) {
            let size = BlockSizeValue::Length(FlowLength::px(size));
            if horizontal {
                style.size.height = size;
            } else {
                style.size.width = size;
            }
        }
        self.format_block(BlockFrame {
            id,
            style,
            edges,
            extents,
            limits,
            inline,
            block,
            percentage_block,
            is_layout_root,
        })
    }

    pub(super) fn own_inline_size(
        &mut self,
        id: AlgorithmNodeId,
        inputs: &LayoutInput,
        edges: &UsedEdges,
        in_blocks: bool,
    ) -> f32 {
        let style = self.tree.nodes[id.index()].block_style;
        let flow = style.flow;
        let horizontal = flow.is_horizontal();
        let orthogonal = horizontal != style.containing_flow.is_horizontal();
        let parent = PhysicalOptionalSize::from_taffy(inputs.parent_size);
        let parent = logical_optional_size(flow, parent);
        let known = PhysicalOptionalSize::from_taffy(inputs.known_dimensions);
        let known_block = logical_optional_size(flow, known).block;
        let containing = if orthogonal {
            Some(
                parent
                    .inline
                    .unwrap_or_else(|| self.orthogonal_space(id, horizontal)),
            )
        } else {
            parent.inline
        };
        let content_sized = is_content_sizing_mode(inputs.sizing_mode);
        let own = if self.has_an_open_area(id) {
            parent.inline
        } else {
            containing
        };
        let axis = AxisBasis {
            horizontal,
            own: own.filter(|space| space.is_finite()),
            cross: parent.block,
            known_cross: known_block,
        };
        let extents = self.asked_extents(id, axis, edges, inputs);
        let asked = inputs.run_mode == RunMode::ComputeSize && inputs.axis == inline_axis(flow);
        let room = match logical_available_size(flow, inputs.available_space).width {
            AlgorithmAvailableSpace::Definite(space) if !(orthogonal && in_blocks) => space,
            AlgorithmAvailableSpace::MinContent if asked || extents.is_min_content() => 0.0,
            AlgorithmAvailableSpace::MaxContent if asked => f32::INFINITY,
            _ => containing
                .filter(|_| orthogonal)
                .map_or(f32::INFINITY, |space| space - edges.outside(horizontal)),
        };
        let fills = in_blocks
            && !orthogonal
            && !style.shrink_to_fit
            && !style.justify_self.fits_content()
            && style.float == FloatSide::None
            && room.is_finite();
        let content = if extents.follows_content(fills) {
            let basis = match known_block.filter(|_| known_block_is_definite(flow, inputs)) {
                Some(block) => Some((block - edges.inside(!horizontal)).max(0.0)).into(),
                None if content_sized && !asked => ContentBasis::default(),
                None => self.content_basis(id, parent.block, edges),
            };
            self.own_content_sizes(id, basis, &extents)
        } else {
            NO_CONTENT
        };
        extents.used((room - extents.padding_border).max(0.0), fills, content)
    }

    fn format_block(&mut self, frame: BlockFrame) -> LayoutOutput {
        let BlockFrame {
            id,
            mut style,
            edges,
            extents,
            limits,
            inline,
            mut block,
            mut percentage_block,
            is_layout_root,
        } = frame;
        let flow = style.flow;
        let inside = edges.padding_border();
        let insets = flow.logical_sides(inside);
        let decoration = insets.block_start + insets.block_end;
        let container_inline = (inline - insets.inline_start - insets.inline_end).max(0.0);
        let slice = self.tree.nodes[id.index()].span_slice;
        let consumed = slice.previous.map_or(0.0, |previous| {
            self.tree.nodes[previous.index()].span_slice.consumed
        });
        if consumed > 0.0
            && let Some(size) = block
        {
            let rest = (size - consumed).max(decoration);
            block = Some(rest);
            percentage_block = Some(rest - decoration);
        }
        let content_block = block.map(|size| (size - decoration).max(0.0));
        let authored = self.tree.nodes[id.index()].block_style;
        let limit_floor = |floor: f32| extents.limited_by(floor, (floor - decoration).max(0.0));
        let quirks_floor = self.quirks_floor(authored, &edges, None).map(limit_floor);

        let columns = self.tree.nodes[id.index()].columns;
        let quirks = self.quirks_inside_block(
            authored,
            columns.is_some(),
            container_inline,
            percentage_block,
            quirks_floor.map(|floor| (floor - decoration).max(0.0)),
        );
        style.establishes_bfc |= columns.is_some();
        let tracks = columns
            .filter(|input| input.direct_inline.is_none())
            .and_then(|input| {
                crate::ColumnTracks::resolve(
                    container_inline,
                    input.gap.resolve(container_inline).max(0.0),
                    input.count,
                    input.width,
                )
            })
            .filter(|tracks| self.supports_column_children(id, flow, tracks.inline_size));
        let content_inline = tracks.map_or(container_inline, |tracks| tracks.inline_size);
        let outer_limit = self.column_block_limit;
        let outer_start = self.column_block_start;
        if let Some(block) = tracks.and(content_block) {
            self.column_block_limit = Some(outer_limit.map_or(block, |outer| outer.min(block)));
        }
        let column_start = if tracks.is_some() {
            0.0
        } else {
            outer_start + insets.block_start
        };

        let mut context = BlockFormattingContext::with_float_state(
            BlockContainingBlock {
                flow,
                content_box: flow.physical_size(LogicalSize {
                    inline: content_inline,
                    block: percentage_block.unwrap_or(0.0),
                }),
            },
            style
                .child_margin_collapse(0.0, None, is_layout_root, false)
                .block_start,
            self.nested_float_state.clone().unwrap_or_default(),
        );
        let children = self.tree.nodes[id.index()].children.clone();
        let mut placed = Vec::with_capacity(children.len());
        let mut boundaries = Vec::new();
        let mut spanning = false;
        for (order, child) in children.into_iter().enumerate() {
            let spans = tracks.is_some() && self.tree.nodes[child.index()].spans_columns;
            if spans != spanning {
                boundaries.push((order, context.finish_column_section()));
                spanning = spans;
            }
            let space = ChildSpace {
                flow,
                inline: Some(if spans {
                    container_inline
                } else {
                    content_inline
                }),
                block: percentage_block,
                quirks,
            };
            let order = order
                .try_into()
                .expect("block child order exceeded u32::MAX");
            self.column_block_start = column_start;
            placed.push(self.place_child(&mut context, child, order, space, spans));
        }

        let all_collapse_through = context.all_children_collapse_through();
        let mut collapse =
            style.child_margin_collapse(0.0, None, is_layout_root, all_collapse_through);
        collapse.block_end &= context.active_margin_may_collapse_with_parent_end();
        let collapses_through =
            style.can_collapse_through(0.0, None, is_layout_root, false, all_collapse_through);
        let mut margins = BlockMarginState::from_box(
            style,
            0.0,
            context.first_child_margin(),
            context.last_child_margin(),
            collapse,
            collapses_through,
        );
        let content_sized = BlockStyle {
            size: crate::BlockDimensions::default(),
            ..style
        };
        let open_end = collapse.block_end
            || collapses_through
            || (block.is_none()
                && context.active_margin_may_collapse_with_parent_end()
                && content_sized
                    .child_margin_collapse(0.0, None, is_layout_root, false)
                    .block_end);
        let flow_block = if is_layout_root || style.establishes_bfc {
            context.used_block_size_containing_floats(open_end)
        } else {
            context.used_block_size_with_margin_collapse(open_end)
        };
        let mut column_layout = tracks.zip(columns).map(|(tracks, columns)| {
            let frame = ColumnFrame {
                tracks,
                fill: columns.fill,
                flow,
                edges: inside,
                available_inline: container_inline,
                content_block,
                flow_block,
                extents,
                outer: outer_limit.map(|limit| (limit, outer_start)),
            };
            self.format_columns(id, frame, &mut placed, boundaries)
        });
        let mut line_columns =
            self.format_line_columns(id, content_block, container_inline, insets, outer_limit);
        let line_extent = line_columns
            .as_ref()
            .and_then(|layout| layout.direct_outer_breaks().last().copied());

        let contained = if flow.is_horizontal() {
            style.size_containment.height
        } else {
            style.size_containment.width
        };
        let content = if contained {
            style.contained_intrinsic_size.along(!flow.is_horizontal())
        } else {
            column_layout
                .as_ref()
                .map_or(flow_block, |columns| columns.plan.block_size)
        };
        let used_block = match block {
            Some(size) => {
                let size = line_extent.unwrap_or(size);
                limits.map_or(size, |(limits, measured)| {
                    limits.limited_by(size, measured.unwrap_or(content))
                })
            },
            None => extents
                .used_by(line_extent.map_or(content, |extent| (extent - decoration).max(0.0))),
        };
        let used_floor =
            if authored.quirks.element == crate::QuirksElement::Body && quirks_floor.is_some() {
                self.quirks_floor(authored, &edges, Some(margins))
                    .map(limit_floor)
            } else {
                quirks_floor
            };
        let used_block = if let Some(floor) = used_floor.filter(|&floor| floor > used_block) {
            margins.collapses_through = false;
            floor
        } else {
            used_block
        };
        if slice.following {
            let used = match self.tree.nodes[id.index()].block_style.box_sizing {
                BlockBoxSizing::ContentBox => (used_block - decoration).max(0.0),
                BlockBoxSizing::BorderBox => used_block,
            };
            self.tree.nodes[id.index()].span_slice.consumed = consumed + used;
        }

        let inner_block = (used_block - decoration).max(0.0);
        let columns = column_layout.as_mut().or(line_columns.as_mut());
        let extent = columns
            .as_ref()
            .map_or(flow_block, |columns| columns.tallest_column());
        let is_split = columns.is_none()
            && outer_limit.is_some_and(|column| {
                self.splits_between_columns(id, outer_start, used_block, column)
            });
        let offset = if is_split {
            0.0
        } else {
            style
                .align_content
                .space_before_blocks(inner_block - extent)
        };
        let mut origin = PhysicalOffset {
            x: inside.left,
            y: inside.top,
        };
        match flow.block_start() {
            PhysicalSide::Left => origin.x += offset,
            PhysicalSide::Right => origin.x -= offset,
            PhysicalSide::Top => origin.y += offset,
            PhysicalSide::Bottom => origin.y -= offset,
        }
        if let Some(columns) = columns {
            columns.content_offset = origin;
        }
        let size_in = |inline| {
            flow.physical_size(LogicalSize {
                inline,
                block: inner_block,
            })
        };
        let content_box = column_layout
            .as_ref()
            .map_or_else(|| size_in(content_inline), |columns| columns.source_size);
        let baselines = self.commit_children(
            placed,
            flow,
            origin,
            content_box,
            tracks.map(|_| size_in(container_inline)),
        );

        let node = &mut self.tree.nodes[id.index()];
        node.column_layout = column_layout.or(line_columns).map(Box::new);
        node.block_margins = Some(margins);
        node.exported_float_state =
            (!style.establishes_bfc).then(|| context.exported_float_state());
        let size = LogicalSize {
            inline,
            block: used_block,
        };
        LayoutOutput {
            baselines,
            ..outer_size(flow, size)
        }
    }

    fn commit_children(
        &mut self,
        placed: Vec<PlacedChild>,
        flow: FlowAxes,
        origin: PhysicalOffset,
        content_box: PhysicalSize,
        spanned_box: Option<PhysicalSize>,
    ) -> taffy::Baselines {
        let mut baselines = taffy::Baselines::NONE;
        for child in placed {
            let node = &self.tree.nodes[child.child.index()];
            if node.kind == AlgorithmKind::Hidden {
                continue;
            }
            let containing = spanned_box
                .filter(|_| node.spans_columns)
                .unwrap_or(content_box);
            let rect = flow.physical_rect(child.logical_rect, containing);
            let mut layout = Layout::with_order(child.order);
            layout.location = taffy::Point {
                x: origin.x + rect.x,
                y: origin.y + rect.y,
            };
            layout.size = child.output.size;
            layout.padding = to_taffy_rect(child.edges.padding);
            layout.border = to_taffy_rect(child.edges.border);
            layout.margin = to_taffy_rect(child.margin);
            if child.static_position {
                layout.static_location = layout.location;
            } else if flow.is_horizontal() && node.block_style.float == FloatSide::None {
                let height = child.output.size.height;
                let overflow = node.style.overflow.y;
                let place = |baseline| {
                    baseline_of_child(baseline, height, overflow)
                        .map(|baseline| layout.location.y + baseline)
                };
                let own = child.output.baselines;
                baselines.first = baselines.first.or_else(|| place(own.first));
                baselines.last = place(own.last).or(baselines.last);
            }
            self.set_unrounded_layout(child.child.into_taffy(), &layout);
        }
        baselines
    }
}

pub(super) fn known_block_is_definite(flow: FlowAxes, inputs: &LayoutInput) -> bool {
    let definite = inputs.known_dimensions_are_definite;
    if flow.is_horizontal() {
        definite.height
    } else {
        definite.width
    }
}

pub(super) fn is_by_ratio(size: f32, transferred: Option<f32>) -> bool {
    transferred.is_some_and(|transferred| (transferred - size).abs() <= 0.01)
}

pub(super) fn outer_size(flow: FlowAxes, size: LogicalSize) -> LayoutOutput {
    let size = flow.physical_size(size);
    LayoutOutput::from_outer_size(taffy::Size {
        width: size.width,
        height: size.height,
    })
}

fn baseline_of_child(baseline: Option<f32>, height: f32, overflow: taffy::Overflow) -> Option<f32> {
    if overflow.is_scroll_container() {
        Some(baseline.unwrap_or(height).min(height).max(0.0))
    } else {
        baseline
    }
}
