use super::content_basis::ContentBasis;
use super::sizes::{AxisBasis, NO_CONTENT};
use super::*;

const REMEMBERED: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::taffy_adapter) struct ContentSizes {
    pub(in crate::taffy_adapter) sizes: IntrinsicSizes,
    first_line: Option<f32>,
}

impl ContentSizes {
    pub(in crate::taffy_adapter) const NOTHING: Self = Self {
        sizes: NO_CONTENT,
        first_line: None,
    };

    fn of(min_content: f32, max_content: f32) -> Self {
        Self {
            sizes: ordered(min_content, max_content),
            first_line: None,
        }
    }
}

pub(super) fn ordered(min_content: f32, max_content: f32) -> IntrinsicSizes {
    let min_content = min_content.max(0.0);
    IntrinsicSizes::new(min_content, max_content.max(min_content)).unwrap_or(NO_CONTENT)
}

fn remember<K, T>(sizes: &mut Vec<(K, T)>, basis: K, value: T) {
    if sizes.len() == REMEMBERED {
        sizes.remove(0);
    }
    sizes.push((basis, value));
}

fn recall<K: PartialEq, T: Copy>(sizes: &[(K, T)], basis: K) -> Option<T> {
    let known = sizes.iter().find(|(known, _)| *known == basis);
    known.map(|(_, value)| *value)
}

#[derive(Clone, Copy, Default)]
struct FloatSums {
    left: f32,
    right: f32,
}

impl FloatSums {
    fn total(self) -> f32 {
        self.left + self.right
    }

    fn add(&mut self, side: FloatSide, size: f32) {
        if side == FloatSide::Right {
            self.right += size;
        } else {
            self.left += size;
        }
    }

    fn clear(&mut self, clear: ClearSide) -> bool {
        let before = self.total();
        if matches!(clear, ClearSide::Left | ClearSide::Both) {
            self.left = 0.0;
        }
        if matches!(clear, ClearSide::Right | ClearSide::Both) {
            self.right = 0.0;
        }
        before != self.total()
    }

    fn beside_line(self, line: f32) -> f32 {
        let floats = self.total();
        let size = line + floats;
        if size - floats < line {
            size.next_up().next_up()
        } else {
            size
        }
    }

    fn beside_box(self, size: f32, (left, right): (f32, f32)) -> f32 {
        let inset = |margin: f32, float: f32| {
            if margin > 0.0 {
                margin.max(float)
            } else {
                float + margin
            }
        };
        size + inset(left, self.left) + inset(right, self.right)
    }
}

impl AlgorithmRun<'_> {
    pub(in crate::taffy_adapter) fn content_sizes(
        &mut self,
        id: AlgorithmNodeId,
        basis: impl Into<ContentBasis>,
    ) -> ContentSizes {
        let mut basis = basis.into();
        if basis.quirks == super::super::quirks::QuirksSpace::default() {
            basis.quirks = self.quirks;
        }
        let basis = self.used_basis(id, basis);
        if let Some(content) = self.replay_content_sizes(id, basis) {
            return content;
        }
        if let Some(content) = recall(&self.tree.nodes[id.index()].content_sizes, basis) {
            return content;
        }
        let content = crate::box_tree::with_box_tree_stack(|| {
            self.with_quirks(basis.quirks, |run| run.compute_content_sizes(id, basis))
        });
        remember(
            &mut self.tree.nodes[id.index()].content_sizes,
            basis,
            content,
        );
        self.note_content_sizes(id, basis, content);
        content
    }

    fn compute_content_sizes(&mut self, id: AlgorithmNodeId, basis: ContentBasis) -> ContentSizes {
        let ContentBasis { block, limits, .. } = basis;
        let node = &self.tree.nodes[id.index()];
        let style = node.block_style;
        let contained = if style.flow.is_horizontal() {
            style.size_containment.width
        } else {
            style.size_containment.height
        };
        if contained {
            let size = style
                .contained_intrinsic_size
                .along(style.flow.is_horizontal());
            return ContentSizes::of(size, size);
        }
        if let Some(sizes) = self.table_intrinsics(id) {
            return ContentSizes::of(sizes.min_content, sizes.max_content);
        }
        let node = &self.tree.nodes[id.index()];
        match node.kind {
            AlgorithmKind::Hidden => ContentSizes::NOTHING,
            AlgorithmKind::Leaf if node.has_context => self.leaf_content_sizes(id, block),
            AlgorithmKind::Table => {
                let size = node.final_layout.size;
                let size = style.flow.logical_size(PhysicalSize {
                    width: size.width,
                    height: size.height,
                });
                ContentSizes::of(size.inline, size.inline)
            },
            AlgorithmKind::Leaf | AlgorithmKind::Block => {
                let quirks =
                    self.quirks_inside_block(style, node.columns.is_some(), 0.0, block, None);
                self.with_quirks(quirks, |run| run.block_content_sizes(id, block))
            },
            AlgorithmKind::Flex => {
                let sizes = self.with_limits(id, limits, |run| run.flex_content_sizes(id, block));
                ContentSizes::of(sizes.min_content, sizes.max_content)
            },
            AlgorithmKind::Grid => {
                let mut size = |space| {
                    self.with_limits(id, limits, |run| run.backend_content_size(id, block, space))
                };
                let max_content = size(AlgorithmAvailableSpace::MaxContent);
                ContentSizes::of(size(AlgorithmAvailableSpace::MinContent), max_content)
            },
        }
    }

    fn leaf_content_sizes(&mut self, id: AlgorithmNodeId, basis: Option<f32>) -> ContentSizes {
        let node = &self.tree.nodes[id.index()];
        let vertical = !node.block_style.flow.is_horizontal();
        let turned = vertical && node.vertical_leaf_intrinsics;
        let mut measure = |kind: IntrinsicSizeKind| {
            let inline = match kind {
                IntrinsicSizeKind::MinContent if turned || !vertical => {
                    AlgorithmAvailableSpace::MinContent
                },
                _ => AlgorithmAvailableSpace::MaxContent,
            };
            let available = if turned {
                AlgorithmSize::new(AlgorithmAvailableSpace::MaxContent, inline)
            } else {
                AlgorithmSize::new(inline, AlgorithmAvailableSpace::MaxContent)
            };
            let laid_out = self.hand_over_contributions(id, basis);
            let size = self
                .content
                .measure(id, AlgorithmSize::new(None, None), available, None);
            let widest = if vertical { size.height } else { size.width };
            let first_line = self.content.first_line_inline_size(id, widest);
            if let Some(line_boxes) = laid_out {
                self.content.swap_line_boxes(id, line_boxes);
            }
            (widest, first_line.map(|first| first.min(widest)))
        };
        let (min_content, _) = measure(IntrinsicSizeKind::MinContent);
        let (max_content, first_line) = measure(IntrinsicSizeKind::MaxContent);
        ContentSizes {
            first_line,
            ..ContentSizes::of(min_content, max_content)
        }
    }

    pub(super) fn backend_content_size(
        &mut self,
        id: AlgorithmNodeId,
        basis: Option<f32>,
        space: AlgorithmAvailableSpace,
    ) -> f32 {
        let flow = self.tree.nodes[id.index()].block_style.flow;
        let edges = self.used_edges(id, 0.0);
        let block_edges = edges.inside(!flow.is_horizontal());
        let known = LogicalOptionalSize {
            inline: None,
            block: basis.map(|basis| basis + block_edges),
        };
        let output = self.lay_out_container(
            id,
            LayoutInput {
                run_mode: RunMode::ComputeSize,
                sizing_mode: SizingMode::ContentSize,
                axis: inline_axis(flow),
                known_dimensions: physical_optional_size(flow, known).into_taffy(),
                known_dimensions_are_definite: DEFINITE,
                parent_size: taffy::Size::NONE,
                available_space: physical_available_size(
                    flow,
                    AlgorithmSize::new(space, AlgorithmAvailableSpace::MaxContent),
                ),
                vertical_margins_are_collapsible: taffy::Line::FALSE,
            },
        );
        let size = flow.logical_size(border_box_size(&output));
        size.inline - edges.inside(flow.is_horizontal())
    }

    fn block_content_sizes(&mut self, id: AlgorithmNodeId, basis: Option<f32>) -> ContentSizes {
        let node = &self.tree.nodes[id.index()];
        let flow = node.block_style.flow;
        let columns = node.columns;
        let children = node.children.clone();
        let mut min_content = 0.0_f32;
        let mut max_content = 0.0_f32;
        let mut spanning = NO_CONTENT;
        let mut floats = FloatSums::default();
        let mut first_line = None;
        let mut on_first_line = true;
        for child in children {
            let node = &self.tree.nodes[child.index()];
            let style = node.block_style;
            if style.is_out_of_flow() || node.kind == AlgorithmKind::Hidden {
                continue;
            }
            let holds_lines =
                (style.anonymous || node.has_context) && !self.tree.sizes_itself(child);
            let spans = columns.is_some() && node.spans_columns;
            let floating = style.float != FloatSide::None;
            let avoids_floats = self.tree.avoids_floats(child);
            let size = self.contribution(child, flow, basis);
            let line = holds_lines
                .then(|| self.content_sizes(child, basis).first_line)
                .flatten();
            if holds_lines && line.is_none() && size.max_content <= 0.0 {
                continue;
            }
            let margins = self.line_margins(child, flow);
            let outer = |size: f32| (size + margins.0 + margins.1).max(0.0);
            if spans {
                spanning.min_content = spanning.min_content.max(outer(size.min_content));
                spanning.max_content = spanning.max_content.max(outer(size.max_content));
                floats = FloatSums::default();
                on_first_line = false;
                continue;
            }
            if (floating || avoids_floats) && style.clear != ClearSide::None {
                max_content = max_content.max(floats.total());
                on_first_line &= !floats.clear(style.clear);
            }
            min_content = min_content.max(outer(size.min_content));
            if floating {
                floats.add(style.float, size.max_content + margins.0 + margins.1);
                max_content = max_content.max(floats.total());
                if on_first_line {
                    first_line = Some(floats.total());
                }
                continue;
            }
            let line = line.map(|line| line + margins.0 + margins.1);
            max_content = max_content.max(if avoids_floats {
                floats.beside_box(size.max_content, margins)
            } else {
                line.map_or(outer(size.max_content), |line| {
                    outer(size.max_content).max(floats.beside_line(line))
                })
            });
            if on_first_line {
                first_line = line.map(|line| line + floats.total()).or(first_line);
                on_first_line = false;
            }
            floats = FloatSums::default();
        }
        if let Some(columns) = columns {
            let count = columns.count.unwrap_or(1).max(1) as f32;
            let gaps = columns.gap.resolve(0.0).max(0.0) * (count - 1.0);
            if let Some(width) = columns.width {
                min_content = min_content.min(width);
                max_content = max_content.max(width).max(min_content) * count + gaps;
            } else {
                min_content = min_content * count + gaps;
                max_content = max_content * count + gaps;
            }
            min_content = min_content.max(spanning.min_content);
            max_content = max_content.max(spanning.max_content);
        }
        ContentSizes {
            first_line,
            ..ContentSizes::of(min_content, max_content)
        }
    }

    pub(super) fn line_margins(&self, id: AlgorithmNodeId, flow: FlowAxes) -> (f32, f32) {
        let margins = flow.logical_sides(self.used_edges(id, 0.0).margins());
        if flow.starts_at_line_left() {
            (margins.inline_start, margins.inline_end)
        } else {
            (margins.inline_end, margins.inline_start)
        }
    }

    pub(in crate::taffy_adapter) fn content_extent(
        &mut self,
        id: AlgorithmNodeId,
        flow: FlowAxes,
    ) -> IntrinsicSizes {
        let own = self.tree.nodes[id.index()].block_style.flow;
        if own.is_horizontal() == flow.is_horizontal() {
            let edges = self.used_edges(id, 0.0);
            let basis = self.content_basis(id, None, &edges);
            return self.content_sizes(id, basis).sizes;
        }
        let edges = self.used_edges(id, 0.0).inside(flow.is_horizontal());
        let outer = self.laid_out_contribution(id, flow, None, None);
        ordered(outer.min_content - edges, outer.max_content - edges)
    }

    pub(in crate::taffy_adapter) fn contribution(
        &mut self,
        id: AlgorithmNodeId,
        flow: FlowAxes,
        containing_block: Option<f32>,
    ) -> IntrinsicSizes {
        let node = &self.tree.nodes[id.index()];
        if node.block_style.flow.is_horizontal() == flow.is_horizontal() {
            if node.table_grid.is_some() || node.table_input.is_some() {
                return self
                    .table_intrinsics(id)
                    .expect("registered table formatting context");
            }
            if let Some(sizes) = node.table_wrapper_intrinsic_sizes {
                return sizes;
            }
            if let Some(size) = node.table_wrapper_inline_size {
                return ordered(size, size);
            }
        }
        let basis = containing_block.filter(|_| node.basis_use.contribution);
        if let Some(sizes) = recall(&node.contributions, basis) {
            return sizes;
        }
        let sizes = self.contribution_beside(id, flow, basis, None);
        remember(&mut self.tree.nodes[id.index()].contributions, basis, sizes);
        sizes
    }

    pub(super) fn contribution_beside(
        &mut self,
        id: AlgorithmNodeId,
        flow: FlowAxes,
        basis: Option<f32>,
        cross: Option<f32>,
    ) -> IntrinsicSizes {
        if self.tree.sizes_itself(id) {
            return self.laid_out_contribution(id, flow, basis, cross);
        }
        let edges = self.used_edges(id, 0.0);
        let horizontal = flow.is_horizontal();
        let axis = AxisBasis {
            horizontal,
            own: None,
            cross: basis,
            known_cross: cross,
        };
        let extents = self.extents(id, axis, &edges);
        let content = if extents.follows_content(false) {
            let basis = match cross {
                Some(cross) => Some((cross - edges.inside(!horizontal)).max(0.0)).into(),
                None => self.content_basis(id, basis, &edges),
            };
            self.own_content_sizes(id, basis, &extents)
        } else {
            NO_CONTENT
        };
        ordered(
            extents.used(0.0, false, content),
            extents.used(f32::INFINITY, false, content),
        )
    }

    fn laid_out_contribution(
        &mut self,
        id: AlgorithmNodeId,
        flow: FlowAxes,
        block: Option<f32>,
        cross: Option<f32>,
    ) -> IntrinsicSizes {
        let style = self.tree.nodes[id.index()].block_style;
        let shrinks = style.replaced && style.flow.is_horizontal() == flow.is_horizontal();
        let mut measure = |inline| {
            let space = ChildSpace {
                flow,
                inline,
                block,
                quirks: self.quirks,
            };
            let output = self.isolated(|run| {
                let known = LogicalOptionalSize {
                    inline: None,
                    block: cross,
                };
                run.compute_child(id, space, known, Surroundings::default())
            });
            flow.logical_size(border_box_size(&output)).inline
        };
        let max_content = measure(None);
        let min_content = if shrinks {
            measure(Some(0.0)).min(max_content)
        } else {
            max_content
        };
        self.mark_layouts_stale(id);
        ordered(min_content, max_content)
    }
}

impl AlgorithmCore {
    pub(super) fn is_empty_box(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        node.kind == AlgorithmKind::Leaf && !node.has_context && !node.block_style.replaced
    }

    pub(super) fn sizes_itself(&self, id: AlgorithmNodeId) -> bool {
        let node = &self.nodes[id.index()];
        let style = node.block_style;
        node.kind == AlgorithmKind::Table
            || (node.kind == AlgorithmKind::Leaf && style.replaced)
            || style.flow.is_horizontal() != style.containing_flow.is_horizontal()
    }
}
