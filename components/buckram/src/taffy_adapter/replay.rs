use std::sync::Arc;

use super::*;
use crate::{Direction, WritingMode};

const MAX_ANSWERS: usize = 24;

#[derive(Clone, Debug, PartialEq)]
struct Answer {
    input: LayoutInput,
    in_block_context: bool,
    output: LayoutOutput,
}

/// Every question one node was asked in a pass, with what it answered.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AnswerLog {
    answers: Vec<Answer>,
    intrinsics: [Option<IntrinsicSizes>; 2],
    last_layout: Option<usize>,
    unusable: bool,
}

impl AnswerLog {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    fn find(&self, input: &LayoutInput, in_block_context: bool) -> Option<usize> {
        self.answers
            .iter()
            .position(|a| a.input == *input && a.in_block_context == in_block_context)
    }

    fn note(&mut self, input: LayoutInput, in_block_context: bool, output: &LayoutOutput) {
        if self.unusable {
            return;
        }
        let index = match self.find(&input, in_block_context) {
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
                    in_block_context,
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
    block_algorithm: Option<BlockAlgorithm>,
    block_deferral: Option<BlockDeferral>,
    block_margins: Option<BlockMarginState>,
    baselines: Baselines,
    subtree_deferral: Option<BlockDeferral>,
    children_admit_intrinsics: bool,
    ratio_follows_block_percentage: [bool; 2],
    layout: Layout,
    parent: Option<ParentTraits>,
}

const EITHER_FLOW: [FlowAxes; 2] = [
    FlowAxes::HORIZONTAL_LTR,
    FlowAxes::new(WritingMode::VerticalRl, Direction::Ltr),
];

fn flow_index(flow: FlowAxes) -> usize {
    usize::from(!flow.is_horizontal())
}

/// All that laying out a node reads from its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ParentTraits {
    kind: AlgorithmKind,
    flex_direction: taffy::FlexDirection,
}

/// Where a node sat on the page, and how close its subtree's edges came to
/// rounding to another pixel. Distances run from -0.5 up to 0.5.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeRounding {
    at: [f32; 2],
    low: [f32; 2],
    high: [f32; 2],
}

impl NodeRounding {
    fn of_edges(at: [f32; 2], edges: [[f32; 6]; 2]) -> Self {
        let distances = edges.map(|edges| edges.map(|edge| edge - (edge + 0.5).floor()));
        Self {
            at,
            low: distances.map(|d| d.into_iter().fold(f32::INFINITY, f32::min)),
            high: distances.map(|d| d.into_iter().fold(f32::NEG_INFINITY, f32::max)),
        }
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
    ratio_follows_block_percentage: [bool; 2],
}

#[derive(Clone)]
pub(super) struct StandIn {
    pub(super) replay: Arc<NodeReplay>,
    rounding: NodeRounding,
    laid_out_as: Option<usize>,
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
        let node = &mut self.nodes[id.index()];
        debug_assert!(node.children.is_empty() && !node.has_context);
        node.kind = replay.kind;
        node.block_algorithm = replay.block_algorithm;
        node.block_deferral = replay.block_deferral;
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

    /// The stand-ins that were asked something their subtree never answered.
    pub fn unanswered_stand_ins(&self) -> Vec<AlgorithmNodeId> {
        self.node_ids()
            .filter(|id| {
                self.nodes[id.index()].stand_in.as_ref().is_some_and(|s| {
                    self.unanswered.contains(id) || s.laid_out_as != s.replay.log.last_layout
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
        let mut pending = vec![(root, [0.0; 2], None)];
        while let Some((id, origin, above)) = pending.pop() {
            let node = &self.nodes[id.index()];
            let layout = &node.unrounded_layout;
            let at = [origin[0] + layout.location.x, origin[1] + layout.location.y];
            order.push((id, above));
            roundings[id.index()] = match &node.stand_in {
                Some(stand_in) => stand_in.rounding.moved_to(at),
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
            pending.extend(
                in_flow
                    .copied()
                    .chain(hoisted)
                    .map(|child| (child, at, Some(id))),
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
        let deferrals = self.float_free_subtree_deferrals();
        let mut traits: Vec<SubtreeTraits> = Vec::with_capacity(self.nodes.len());
        let mut admits = Vec::with_capacity(self.nodes.len());
        let mut replays = Vec::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            if let Some(stand_in) = &node.stand_in {
                traits.push(SubtreeTraits {
                    plain: true,
                    floats: false,
                    ratio_follows_block_percentage: stand_in.replay.ratio_follows_block_percentage,
                });
                admits.push(stand_in.replay.children_admit_intrinsics);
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
                        || (!is_opaque_formatting_root(style)
                            && below(child).is_none_or(|t| t.floats))
                });
            let ratio_follows_block_percentage = EITHER_FLOW.map(|flow| {
                node.children.iter().any(|child| {
                    let style = self.nodes[child.index()].block_style;
                    !style.is_out_of_flow()
                        && (own_ratio_follows_block_percentage(style, flow)
                            || below(child).is_some_and(|t| {
                                t.ratio_follows_block_percentage[flow_index(flow)]
                            }))
                })
            });
            traits.push(SubtreeTraits {
                plain,
                floats,
                ratio_follows_block_percentage,
            });
            let children_admit = node.children.iter().all(|child| {
                admits.get(child.index()).copied().unwrap_or(false)
                    && self.intrinsic_node_admitted(*child, false, false)
            });
            admits.push(children_admit);
            let usable = plain
                && !floats
                && !node.has_context
                && node.kind != AlgorithmKind::Table
                && node.kind != AlgorithmKind::Hidden
                && !node.log.unusable
                && node.log.last_layout.is_some();
            replays.push(usable.then(|| {
                Arc::new(NodeReplay {
                    kind: node.kind,
                    log: node.log.clone(),
                    block_algorithm: node.block_algorithm,
                    block_deferral: node.block_deferral,
                    block_margins: node.block_margins,
                    baselines: node.baselines,
                    subtree_deferral: deferrals[index],
                    children_admit_intrinsics: children_admit,
                    ratio_follows_block_percentage,
                    layout: node.unrounded_layout,
                    parent: node.parent.map(|parent| ParentTraits {
                        kind: self.nodes[parent.index()].kind,
                        flex_direction: self.nodes[parent.index()].style.flex_direction,
                    }),
                })
            }));
        }
        replays
    }

    fn float_free_subtree_deferrals(&mut self) -> Vec<Option<BlockDeferral>> {
        let ids = self.node_ids().collect::<Vec<_>>();
        let mut measure = |_: AlgorithmSize<Option<f32>>,
                           _: AlgorithmSize<AlgorithmAvailableSpace>,
                           _: AlgorithmNodeId,
                           _: Option<&FloatLineConstraints>,
                           _: bool| {
            (
                AlgorithmSize::new(0.0, 0.0),
                crate::ColumnLineMeasure::default(),
            )
        };
        let run = AlgorithmRun {
            tree: self,
            measure: &mut measure,
            line_constraints: None,
            nested_float_state: None,
            resolved_shrink_to_fit: None,
            fixed_leaf_intrinsics_enabled: false,
            record_column_lines: false,
            column_block_limit: None,
            column_block_start: 0.0,
        };
        ids.into_iter()
            .map(|id| {
                (run.tree.kind(id) == AlgorithmKind::Block)
                    .then(|| {
                        run.block_subtree_deferral_with_float_state(id, &mut false, &mut false)
                    })
                    .flatten()
            })
            .collect()
    }

    pub(super) fn stand_in_replay(&self, id: AlgorithmNodeId) -> Option<&NodeReplay> {
        self.nodes[id.index()]
            .stand_in
            .as_ref()
            .map(|stand_in| &*stand_in.replay)
    }
}

impl NodeReplay {
    /// Whether whatever surrounds the node would be laid out the same around both.
    pub fn answers_like(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.log == other.log
            && self.block_algorithm == other.block_algorithm
            && self.block_deferral == other.block_deferral
            && self.block_margins == other.block_margins
            && self.baselines == other.baselines
            && self.subtree_deferral == other.subtree_deferral
            && self.children_admit_intrinsics == other.children_admit_intrinsics
            && self.ratio_follows_block_percentage == other.ratio_follows_block_percentage
    }

    pub(super) fn ratio_follows_block_percentage(&self, flow: FlowAxes) -> bool {
        self.ratio_follows_block_percentage[flow_index(flow)]
    }

    pub(super) fn subtree_deferral(&self) -> Option<BlockDeferral> {
        self.subtree_deferral
    }

    pub(super) fn children_admit_intrinsics(&self) -> bool {
        self.children_admit_intrinsics
    }

    pub(super) fn baselines(&self) -> Baselines {
        self.baselines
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
        let traits = replay.parent.unwrap_or(ParentTraits {
            kind: AlgorithmKind::Block,
            flex_direction: taffy::FlexDirection::Row,
        });
        let style = Style {
            flex_direction: traits.flex_direction,
            ..Style::default()
        };
        self.new_with_children_and_block_style(
            traits.kind,
            BlockStyle::default(),
            style,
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
                let mut floats = taffy::BlockFormattingContext::new();
                let mut outer = floats.root_block_context();
                let mut inner = answer
                    .in_block_context
                    .then(|| outer.sub_context(0.0, [0.0, 0.0]));
                run.compute_node(node.into_taffy(), answer.input, inner.as_mut());
            }
            for (mode, known) in log.intrinsics.iter().enumerate() {
                if known.is_some() && run.tree.nodes[node.index()].log.intrinsics[mode].is_none() {
                    run.fixed_leaf_intrinsics_enabled = mode == 1;
                    let _ = run.measure_intrinsic_inline_subtree(node, None);
                    run.fixed_leaf_intrinsics_enabled = false;
                }
            }
            let mut layout = replay.layout;
            layout.location = taffy::Point { x: at[0], y: at[1] };
            run.tree.nodes[node.index()].unrounded_layout = layout;
            round_layout(run, parent.into_taffy());
            run.tree.propagate_baselines();
        });
    }
}

impl AlgorithmRun<'_> {
    pub(super) fn note_answer(
        &mut self,
        node: AlgorithmNodeId,
        input: LayoutInput,
        in_block_context: bool,
        among_floats: bool,
        output: &LayoutOutput,
    ) {
        if !self.tree.recording {
            return;
        }
        let shaped_by_floats =
            among_floats || self.line_constraints.is_some() || self.nested_float_state.is_some();
        let in_columns = self.column_block_limit.is_some() || self.record_column_lines;
        let log = &mut self.tree.nodes[node.index()].log;
        log.unusable |= shaped_by_floats || in_columns;
        log.note(input, in_block_context, output);
    }

    pub(super) fn replay_answer(
        &mut self,
        node: AlgorithmNodeId,
        input: &LayoutInput,
        in_block_context: bool,
        among_floats: bool,
    ) -> LayoutOutput {
        let unknown = among_floats
            || self.line_constraints.is_some()
            || self.nested_float_state.is_some()
            || self.column_block_limit.is_some()
            || self.record_column_lines;
        let stand_in = self.tree.nodes[node.index()]
            .stand_in
            .as_mut()
            .expect("only a stand-in replays");
        let log = &stand_in.replay.log;
        if !unknown && let Some(index) = log.find(input, in_block_context) {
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

    pub(super) fn note_intrinsics(&mut self, node: AlgorithmNodeId, sizes: IntrinsicSizes) {
        if self.tree.recording {
            let mode = usize::from(self.fixed_leaf_intrinsics_enabled);
            self.tree.nodes[node.index()].log.intrinsics[mode] = Some(sizes);
        }
    }

    pub(super) fn replay_intrinsics(
        &mut self,
        node: AlgorithmNodeId,
        orthogonal: bool,
    ) -> Option<IntrinsicSizes> {
        let mode = usize::from(self.fixed_leaf_intrinsics_enabled);
        let known = self.tree.stand_in_replay(node)?.log.intrinsics[mode];
        Some(known.filter(|_| !orthogonal).unwrap_or_else(|| {
            self.tree.unanswered.insert(node);
            IntrinsicSizes::new(0.0, 0.0).expect("zero intrinsic sizes are valid")
        }))
    }
}
