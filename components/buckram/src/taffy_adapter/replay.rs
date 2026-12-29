use std::sync::Arc;

use super::quirks::QuirksSpace;
use super::*;

const MAX_ANSWERS: usize = 24;

#[derive(Clone, Debug, PartialEq)]
struct Answer {
    input: LayoutInput,
    quirks: QuirksSpace,
    output: LayoutOutput,
}

/// Every question one node was asked in a pass, with what it answered.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AnswerLog {
    answers: Vec<Answer>,
    content_sizes: Vec<(ContentBasis, ContentSizes)>,
    last_layout: Option<usize>,
    unusable: bool,
}

impl AnswerLog {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    fn find(&self, input: &LayoutInput, quirks: QuirksSpace) -> Option<usize> {
        self.answers
            .iter()
            .position(|a| a.input == *input && a.quirks == quirks)
    }

    fn content_sizes(&self, basis: ContentBasis) -> Option<ContentSizes> {
        let known = self.content_sizes.iter().find(|(known, _)| *known == basis);
        known.map(|(_, content)| *content)
    }

    fn note(&mut self, input: LayoutInput, quirks: QuirksSpace, output: &LayoutOutput) {
        if self.unusable {
            return;
        }
        let index = match self.find(&input, quirks) {
            Some(index) => {
                self.answers[index].output = output.clone();
                index
            },
            None if self.answers.len() == MAX_ANSWERS => {
                self.unusable = true;
                return;
            },
            None => {
                self.answers.push(Answer {
                    input,
                    quirks,
                    output: output.clone(),
                });
                self.answers.len() - 1
            },
        };
        if input.run_mode == RunMode::PerformLayout {
            self.last_layout = Some(index);
        }
        self.unusable |= !output.oof_candidates.is_empty();
    }
}

/// What a laid-out node answered, enough to stand in for its unchanged subtree.
#[derive(Clone, Debug)]
pub struct NodeReplay {
    kind: AlgorithmKind,
    log: AnswerLog,
    answers_before_positioning: Option<Box<AnswerLog>>,
    block_margins: Option<BlockMarginState>,
    baselines: Baselines,
    line_baselines: Baselines,
    basis_use: basis_use::BasisUse,
    pulls_up: bool,
    layout: Layout,
    parent: Option<AlgorithmKind>,
    table_wrapper: Option<(f32, Option<IntrinsicSizes>)>,
}

/// Where a node sat on the page, and how close its subtree's edges came to
/// rounding to another pixel. Distances run from -0.5 up to 0.5.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeRounding {
    at: [f32; 2],
    low: [f32; 2],
    high: [f32; 2],
    exact: bool,
}

impl NodeRounding {
    fn of_edges(at: [f32; 2], edges: [[f32; 6]; 2]) -> Self {
        let distances = edges.map(|edges| edges.map(|edge| edge - (edge + 0.5).floor()));
        Self {
            at,
            low: distances.map(|d| d.into_iter().fold(f32::INFINITY, f32::min)),
            high: distances.map(|d| d.into_iter().fold(f32::NEG_INFINITY, f32::max)),
            exact: false,
        }
    }

    fn exact(at: [f32; 2]) -> Self {
        Self {
            at,
            low: [f32::INFINITY; 2],
            high: [f32::NEG_INFINITY; 2],
            exact: true,
        }
    }

    pub fn is_exact(&self) -> bool {
        self.exact
    }

    pub fn include(&mut self, other: &Self) {
        for axis in 0..2 {
            self.low[axis] = self.low[axis].min(other.low[axis]);
            self.high[axis] = self.high[axis].max(other.high[axis]);
        }
    }

    /// The same subtree elsewhere, if every edge moves by one whole number of pixels.
    pub fn moved_to(&self, at: [f32; 2]) -> Option<Self> {
        let mut moved = *self;
        moved.at = at;
        if self.exact {
            return Some(moved);
        }
        for axis in 0..2 {
            let shift = at[axis] - self.at[axis];
            let rest = shift - shift.round();
            if rest == 0.0 {
                continue;
            }
            // Sums of binary fractions carry no error, so an exact half is safe.
            let exact = [self.at[axis], at[axis], self.low[axis], self.high[axis]]
                .iter()
                .all(|value| (value * 64.0).fract() == 0.0);
            let slack = if exact {
                0.0
            } else {
                1.0 / 1024.0 + at[axis].abs() * 1e-6
            };
            let fits = |rest: f32| {
                self.low[axis] + rest >= -0.5 + slack && self.high[axis] + rest < 0.5 - slack
            };
            let rest = [rest, rest - 1.0, rest + 1.0]
                .into_iter()
                .find(|rest| fits(*rest))?;
            moved.low[axis] += rest;
            moved.high[axis] += rest;
        }
        Some(moved)
    }
}

#[derive(Clone, Copy)]
struct SubtreeTraits {
    plain: bool,
    floats: bool,
}

#[derive(Clone)]
pub(super) struct StandIn {
    pub(super) replay: Arc<NodeReplay>,
    rounding: NodeRounding,
    laid_out_as: Option<usize>,
}

impl StandIn {
    pub(super) fn reset_layout(&mut self) {
        self.laid_out_as = None;
    }
}

impl AlgorithmCore {
    pub fn record_answers(&mut self) {
        self.recording = true;
    }

    /// Makes a childless node answer for the subtree `replay` was taken from.
    pub fn stand_in(
        &mut self,
        id: AlgorithmNodeId,
        replay: Arc<NodeReplay>,
        rounding: NodeRounding,
    ) {
        if let Some((size, intrinsic)) = replay.table_wrapper {
            self.set_table_wrapper_inline_size(id, size);
            self.nodes[id.index()].table_wrapper_intrinsic_sizes = intrinsic;
        }
        let node = &mut self.nodes[id.index()];
        debug_assert!(node.children.is_empty() && !node.has_context);
        node.kind = replay.kind;
        node.basis_use = replay.basis_use;
        node.pulls_up = replay.pulls_up;
        node.block_margins = replay.block_margins;
        node.stand_in = Some(Box::new(StandIn {
            replay,
            rounding,
            laid_out_as: None,
        }));
    }

    pub fn is_stand_in(&self, id: AlgorithmNodeId) -> bool {
        self.nodes[id.index()].stand_in.is_some()
    }

    pub fn needs_positioning_replay(&self) -> bool {
        !self.positions_resolved
            && self.nodes.iter().any(|node| {
                node.stand_in
                    .as_ref()
                    .is_some_and(|stand_in| stand_in.replay.answers_before_positioning.is_some())
            })
    }

    /// The stand-ins that were asked something their subtree never answered.
    pub fn unanswered_stand_ins(&self, final_pass: bool) -> Vec<AlgorithmNodeId> {
        self.node_ids()
            .filter(|id| {
                self.nodes[id.index()].stand_in.as_ref().is_some_and(|s| {
                    self.unanswered.contains(id)
                        || (final_pass
                            && s.laid_out_as
                                != s.replay.answers(self.positions_resolved).last_layout)
                })
            })
            .collect()
    }

    /// How each node under `root` met the pixel grid, and the node it was placed
    /// from. `None` for a stand-in whose subtree would round differently where it
    /// is now.
    pub fn node_roundings(
        &self,
        root: AlgorithmNodeId,
    ) -> (Vec<Option<NodeRounding>>, Vec<Option<AlgorithmNodeId>>) {
        let mut roundings: Vec<Option<NodeRounding>> = vec![None; self.nodes.len()];
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut pending = vec![(root, [0.0; 2], None, false)];
        while let Some((id, origin, above, exact)) = pending.pop() {
            let node = &self.nodes[id.index()];
            let layout = &node.unrounded_layout;
            let at = [origin[0] + layout.location.x, origin[1] + layout.location.y];
            order.push((id, above));
            roundings[id.index()] = match &node.stand_in {
                Some(stand_in) if stand_in.rounding.exact != exact => None,
                Some(stand_in) => stand_in.rounding.moved_to(at),
                None if exact => Some(NodeRounding::exact(at)),
                None => {
                    let edges = |at: f32, size: f32, start: [f32; 2], end: [f32; 2]| {
                        let far = at + size;
                        [
                            at,
                            at + start[0],
                            at + start[1],
                            far - end[0],
                            far - end[1],
                            far,
                        ]
                    };
                    let (border, padding) = (layout.border, layout.padding);
                    let x = edges(
                        at[0],
                        layout.size.width,
                        [border.left, padding.left],
                        [border.right, padding.right],
                    );
                    let y = edges(
                        at[1],
                        layout.size.height,
                        [border.top, padding.top],
                        [border.bottom, padding.bottom],
                    );
                    Some(NodeRounding::of_edges(at, [x, y]))
                },
            };
            let in_flow = node
                .children
                .iter()
                .filter(|child| !self.nodes[child.index()].style.position.is_out_of_flow());
            let hoisted = node
                .hoisted_children
                .iter()
                .map(|id| AlgorithmNodeId::from_taffy(*id));
            let exact = exact || node.kind == AlgorithmKind::Leaf;
            pending.extend(
                in_flow
                    .copied()
                    .chain(hoisted)
                    .map(|child| (child, at, Some(id), exact)),
            );
        }
        let mut placed_from = vec![None; self.nodes.len()];
        for (id, above) in order.into_iter().rev() {
            placed_from[id.index()] = above;
            if let (Some(above), Some(own)) = (above, roundings[id.index()])
                && let Some(above) = &mut roundings[above.index()]
            {
                above.include(&own);
            }
        }
        (roundings, placed_from)
    }

    /// One replay per node, `None` where a subtree cannot be stood in for.
    pub fn node_replays(&mut self) -> Vec<Option<Arc<NodeReplay>>> {
        let mut traits: Vec<SubtreeTraits> = Vec::with_capacity(self.nodes.len());
        let mut lines: Vec<Baselines> = Vec::with_capacity(self.nodes.len());
        let mut replays = Vec::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            if let Some(stand_in) = &node.stand_in {
                traits.push(SubtreeTraits {
                    plain: true,
                    floats: false,
                });
                lines.push(stand_in.replay.line_baselines);
                replays.push(Some(stand_in.replay.clone()));
                continue;
            }
            let ordered = node.children.iter().all(|child| child.index() < index);
            let below = |child: &AlgorithmNodeId| traits.get(child.index()).copied();
            let plain = ordered
                && node.block_style.flow.is_horizontal()
                && node.block_style.containing_flow.is_horizontal()
                && node.columns.is_none()
                && node.sequential_multicol.is_none()
                && !node.spans_columns
                && node
                    .children
                    .iter()
                    .all(|c| below(c).is_some_and(|t| t.plain));
            let floats = !ordered
                || node.children.iter().any(|child| {
                    let style = self.nodes[child.index()].block_style;
                    style.float != FloatSide::None
                        || style.clear != ClearSide::None
                        || (!self.avoids_floats(*child) && below(child).is_none_or(|t| t.floats))
                });
            traits.push(SubtreeTraits { plain, floats });
            let line_baselines = self.line_baselines_of(AlgorithmNodeId(index as u32), |child| {
                lines.get(child.index()).copied().unwrap_or_default()
            });
            lines.push(line_baselines);
            let usable = plain
                && !floats
                && !node.has_context
                && node.kind != AlgorithmKind::Table
                && node.kind != AlgorithmKind::Hidden
                && !node.log.unusable
                && node
                    .answers_before_positioning
                    .as_ref()
                    .is_none_or(|log| !log.unusable)
                && node.log.last_layout.is_some();
            replays.push(usable.then(|| {
                Arc::new(NodeReplay {
                    kind: node.kind,
                    log: node.log.clone(),
                    answers_before_positioning: node.answers_before_positioning.clone(),
                    block_margins: node.block_margins,
                    baselines: node.baselines,
                    line_baselines,
                    basis_use: node.basis_use,
                    pulls_up: node.pulls_up,
                    layout: node.unrounded_layout,
                    table_wrapper: self.table_replay_width(node).or_else(|| {
                        node.table_wrapper_inline_size
                            .map(|size| (size, node.table_wrapper_intrinsic_sizes))
                    }),
                    parent: node.parent.map(|parent| self.nodes[parent.index()].kind),
                })
            }));
        }
        replays
    }

    pub(super) fn stand_in_replay(&self, id: AlgorithmNodeId) -> Option<&NodeReplay> {
        self.nodes[id.index()]
            .stand_in
            .as_ref()
            .map(|stand_in| &*stand_in.replay)
    }
}

impl NodeReplay {
    fn answers(&self, positions_resolved: bool) -> &AnswerLog {
        if positions_resolved {
            &self.log
        } else {
            self.answers_before_positioning
                .as_deref()
                .unwrap_or(&self.log)
        }
    }

    /// Whether whatever surrounds the node would be laid out the same around both.
    pub fn answers_like(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.log == other.log
            && self.answers_before_positioning == other.answers_before_positioning
            && self.block_margins == other.block_margins
            && self.baselines == other.baselines
            && self.line_baselines == other.line_baselines
            && self.basis_use == other.basis_use
            && self.pulls_up == other.pulls_up
    }

    pub(super) fn baselines(&self) -> Baselines {
        self.baselines
    }

    pub(super) fn line_baselines(&self) -> Baselines {
        self.line_baselines
    }
}

impl<Context, Source> AlgorithmTree<Context, Source> {
    /// A parent that `child` cannot tell from the one `replay` was recorded under.
    pub fn new_parent_like(
        &mut self,
        replay: &NodeReplay,
        child: AlgorithmNodeId,
        source: Source,
    ) -> AlgorithmNodeId {
        self.new_with_children(
            replay.parent.unwrap_or(AlgorithmKind::Block),
            Style::default(),
            &[child],
            source,
        )
    }

    /// Asks `node`, alone under `parent`, what `replay` was asked, and puts it at `at`.
    pub fn answer_again<Measure>(
        &mut self,
        parent: AlgorithmNodeId,
        node: AlgorithmNodeId,
        replay: &NodeReplay,
        at: [f32; 2],
        measure: Measure,
    ) where
        Measure: FnMut(
            AlgorithmSize<Option<f32>>,
            AlgorithmSize<AlgorithmAvailableSpace>,
            AlgorithmNodeId,
            Option<&mut Context>,
            Option<&FloatLineConstraints>,
        ) -> AlgorithmSize<f32>,
    {
        self.run_with_measure(measure, |run| {
            let log = &replay.log;
            for answer in log
                .answers
                .iter()
                .chain(log.last_layout.map(|last| &log.answers[last]))
            {
                run.with_quirks(answer.quirks, |run| run.compute_node(node, answer.input));
            }
            for (basis, _) in &log.content_sizes {
                run.content_sizes(node, *basis);
            }
            let mut layout = replay.layout;
            layout.location = taffy::Point { x: at[0], y: at[1] };
            run.set_unrounded_layout(node.into_taffy(), &layout);
            run.finish(parent);
        });
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn note_answer(
        &mut self,
        node: AlgorithmNodeId,
        input: LayoutInput,
        output: &LayoutOutput,
    ) {
        if !self.tree.recording {
            return;
        }
        let shaped_by_floats = self.line_constraints.is_some() || self.nested_float_state.is_some();
        let in_columns = self.column_block_limit.is_some() || self.record_column_lines;
        let log = &mut self.tree.nodes[node.index()].log;
        log.unusable |= shaped_by_floats || in_columns;
        log.note(input, self.quirks, output);
    }

    pub(super) fn replay_answer(
        &mut self,
        node: AlgorithmNodeId,
        input: &LayoutInput,
    ) -> LayoutOutput {
        let unknown = self.line_constraints.is_some()
            || self.nested_float_state.is_some()
            || self.column_block_limit.is_some()
            || self.record_column_lines;
        let stand_in = self.tree.nodes[node.index()]
            .stand_in
            .as_mut()
            .expect("only a stand-in replays");
        let log = stand_in.replay.answers(self.tree.positions_resolved);
        if !unknown && let Some(index) = log.find(input, self.quirks) {
            if input.run_mode == RunMode::PerformLayout {
                stand_in.laid_out_as = Some(index);
            }
            return log.answers[index].output.clone();
        }
        self.tree.unanswered.insert(node);
        LayoutOutput::from_outer_size(taffy::Size {
            width: input.known_dimensions.width.unwrap_or(0.0),
            height: input.known_dimensions.height.unwrap_or(0.0),
        })
    }

    pub(super) fn note_content_sizes(
        &mut self,
        node: AlgorithmNodeId,
        basis: ContentBasis,
        content: ContentSizes,
    ) {
        let log = &mut self.tree.nodes[node.index()].log;
        if self.tree.recording && log.content_sizes(basis).is_none() {
            log.content_sizes.push((basis, content));
        }
    }

    pub(super) fn replay_content_sizes(
        &mut self,
        node: AlgorithmNodeId,
        basis: ContentBasis,
    ) -> Option<ContentSizes> {
        let known = self
            .tree
            .stand_in_replay(node)?
            .answers(self.tree.positions_resolved)
            .content_sizes(basis);
        Some(known.unwrap_or_else(|| {
            self.tree.unanswered.insert(node);
            ContentSizes::NOTHING
        }))
    }
}
