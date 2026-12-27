use super::{containers::settled_styles, *};

pub fn layout<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_width: f32,
    viewport_height: f32,
) -> Result<LiveryLayout<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let image_sources = HashMap::new();
    let viewport = ViewportSizes::uniform(viewport_width, viewport_height);
    let resolved = settled_styles(dom, styles, viewport, &image_sources, None)?;
    layout_impl(
        dom,
        &resolved,
        viewport_width,
        viewport_height,
        &image_sources,
    )
}

pub fn estimated_used_value_context<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_width: f32,
    viewport_height: f32,
    node: D::NodeId,
) -> Result<Option<UsedValueContext>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let fragments = layout(dom, styles, viewport_width, viewport_height)?;
    Ok(used_values(styles, &fragments, node))
}

pub fn used_value_context_with_text_system<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_width: f32,
    viewport_height: f32,
    viewport: ViewportSizes,
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
    node: D::NodeId,
) -> Result<Option<UsedValueContext>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let (resolved, fragments) = layout_with_text_system(
        dom,
        styles,
        viewport_width,
        viewport_height,
        viewport,
        text,
        image_sources,
    )?;
    Ok(used_values(&resolved, &fragments, node))
}

pub fn layout_with_text_system<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_width: f32,
    viewport_height: f32,
    viewport: ViewportSizes,
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Result<ResolvedLayout<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let styles = settled_styles(dom, styles, viewport, image_sources, Some(text))?;
    let viewport_size = (viewport_width, viewport_height);
    let fragments = lay_out_settled(dom, &styles, viewport_size, text, image_sources)?;
    Ok((styles, fragments))
}

pub(in crate::layout) fn lay_out_settled<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_size: (f32, f32),
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Result<LiveryLayout<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    taffy_style::reset_calc_scratch();
    let boxes = GeneratedBoxTree::from_dom(dom, styles);
    let mut layout = layout_inline_groups(dom, styles, boxes, viewport_size, text, image_sources)?;
    layout.prepare_text_controls(dom, styles, text, dom.document(), None);
    Ok(layout)
}

const POSITIONED_ROUNDS: usize = 32;

pub(in crate::layout) fn layout_impl<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    viewport_width: f32,
    viewport_height: f32,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Result<LiveryLayout<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    taffy_style::reset_calc_scratch();
    let boxes = GeneratedBoxTree::from_dom(dom, styles);
    let mut state = BuildState::new(dom, styles, &boxes, image_sources);
    state.tree.set_initial_containing_block(PhysicalSize {
        width: viewport_width,
        height: viewport_height,
    });
    let children = boxes
        .roots()
        .iter()
        .filter_map(|box_id| {
            state
                .build_box(
                    *box_id,
                    None,
                    16.0,
                    (Some(viewport_width), Some(viewport_height)),
                )
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let initial_containing_block = BlockStyle {
        size: BlockDimensions::new(
            BlockSizeValue::Length(FlowLength::px(viewport_width)),
            BlockSizeValue::Length(FlowLength::px(viewport_height)),
        ),
        flow: boxes.initial_flow(),
        containing_flow: boxes.initial_flow(),
        ..BlockStyle::default()
    };
    let root = state.tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        initial_containing_block,
        Style {
            display: Display::Block,
            size: Size {
                width: Dimension::length(viewport_width),
                height: Dimension::length(viewport_height),
            },
            ..Style::default()
        },
        &children,
        None,
    );

    state.apply_buckram_table_layout();
    let table_paint = state.table_paint_plane();
    let tables = table_paint.fragments();
    let mut settled = SettledBoxes::new();
    let mut positioned_intrinsics = HashMap::new();
    let mut to_measure = None;
    let mut rounds = 0;
    let mut fragments = loop {
        rounds += 1;
        state.tree.compute_layout_with_measure(
            root,
            AlgorithmSize::new(
                AlgorithmAvailableSpace::Definite(viewport_width),
                AlgorithmAvailableSpace::Definite(viewport_height),
            ),
            |known, available, _, context, _| {
                measure_text_algorithm_node(known, available, context)
            },
        );
        let mut fragments = FragmentTree::default();
        let mut output = FragmentOutput {
            fragments: &mut fragments,
            column: None,
        };
        collect_fragments(
            &state.tree,
            &boxes,
            root,
            FragmentCursor {
                origin: Point { x: 0.0, y: 0.0 },
                containing: Fragment {
                    x: 0.0,
                    y: 0.0,
                    width: viewport_width,
                    height: viewport_height,
                },
                parent: None,
            },
            &tables,
            &mut output,
        )?;
        let positioned = state
            .tree
            .node_ids()
            .filter_map(|node| state.tree.source(node).map(|box_id| (box_id, node)))
            .filter(|(box_id, _)| {
                matches!(
                    boxes[*box_id].positioning,
                    PositioningScheme::Absolute | PositioningScheme::Fixed
                ) && boxes[*box_id].display.internal_table.is_none()
            })
            .collect::<Vec<_>>();
        positioned_intrinsics.extend(positioned_intrinsic_sizes(
            &mut state.tree,
            to_measure.as_deref().unwrap_or(&positioned),
            |known, available, _, context, _| {
                measure_text_algorithm_node(known, available, context)
            },
        ));
        let placements = positioned_placements(
            &fragments,
            &boxes,
            styles,
            dom,
            image_sources,
            &positioned_intrinsics,
            viewport_width,
            viewport_height,
            None,
        );
        let resized = settle_positioned_sizes(
            &mut state.tree,
            &positioned,
            &placements,
            &positioned_intrinsics,
            &mut settled,
        );
        if resized.nodes.is_empty() || rounds == POSITIONED_ROUNDS {
            break fragments;
        }
        state.format_rows_around(&resized.nodes);
        to_measure = Some(resized.to_measure);
    };
    state.verify_table_layout(|box_id| {
        fragments
            .fragments_for_box(box_id)
            .next()
            .map(|fragment| Fragment {
                x: fragment.x,
                y: fragment.y,
                width: fragment.width,
                height: fragment.height,
            })
    });
    let table_shadow = std::mem::take(&mut state.table_shadow);
    drop(state);
    apply_relative_positioning(
        &mut fragments,
        &boxes,
        styles,
        dom,
        None,
        PhysicalSize {
            width: viewport_width,
            height: viewport_height,
        },
        None,
    );
    apply_absolute_and_fixed_positioning(
        &mut fragments,
        &boxes,
        styles,
        dom,
        None,
        image_sources,
        &positioned_intrinsics,
        viewport_width,
        viewport_height,
        None,
    );
    Ok(LiveryLayout::new(
        (viewport_width, viewport_height),
        LayoutResult::new(boxes.into_tree(), fragments),
        None,
        table_paint,
        table_shadow,
    ))
}

pub(in crate::layout) fn layout_inline_groups<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: GeneratedBoxTree<D::NodeId>,
    viewport: (f32, f32),
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
) -> Result<LiveryLayout<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let pass = format_inline_groups(
        dom,
        styles,
        &boxes,
        viewport,
        text,
        image_sources,
        None,
    )?
    .ok_or_else(|| LayoutError::retained_state("a full pass reuses nothing"))?;
    let mut layout = LiveryLayout::new(
        viewport,
        LayoutResult::new(boxes.into_tree(), pass.fragments),
        Some(pass.text_frame),
        pass.table_paint,
        pass.table_shadow,
    );
    layout.replay = pass.replay;
    Ok(layout)
}

/// What one formatting pass produced, before it becomes or updates a layout.
pub(in crate::layout) struct InlinePass<Id> {
    pub(in crate::layout) fragments: FragmentTree,
    pub(in crate::layout) text_frame: TextFrame<Id>,
    pub(in crate::layout) table_paint: TablePaintPlane,
    pub(in crate::layout) table_shadow: TableShadowLedger,
    pub(in crate::layout) replay: ReplayPlane,
    pub(in crate::layout) reused: Vec<Reused>,
}

/// Formats the page. With `reuse`, unchanged subtrees answer from the previous
/// layout; `None` comes back when one of them could not.
#[expect(
    clippy::too_many_arguments,
    reason = "one pass borrows every layout input and the layout it may reuse"
)]
pub(in crate::layout) fn format_inline_groups<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: &GeneratedBoxTree<D::NodeId>,
    viewport: (f32, f32),
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
    reuse: Option<&Reuse<'_>>,
) -> Result<Option<InlinePass<D::NodeId>>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let (viewport_width, viewport_height) = viewport;
    let mut state = InlineBuildState::new(dom, styles, boxes, text, image_sources, reuse);
    state.tree.record_answers();
    state.set_viewport(viewport);
    let alone = reuse.and_then(Reuse::alone);
    let built_from = alone.map_or(
        BuiltFrom {
            containing_size: (Some(viewport_width), Some(viewport_height)),
            containing_flow: boxes.initial_flow(),
            parent_font_size: 16.0,
        },
        |alone| alone.built_from,
    );
    let children = alone
        .map_or(boxes.roots(), |alone| std::slice::from_ref(&alone.root))
        .iter()
        .filter_map(|box_id| {
            state
                .build_box(
                    *box_id,
                    None,
                    built_from.parent_font_size,
                    built_from.containing_size,
                )
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    if reuse.is_some_and(Reuse::has_missed) {
        return Ok(None);
    }
    let root = match alone {
        Some(alone) => {
            let [child] = *children.as_slice() else {
                return Ok(None);
            };
            state.tree.new_parent_like(&alone.node, child, Vec::new())
        },
        None => state.tree.new_with_children_and_block_style(
            AlgorithmKind::Block,
            BlockStyle {
                size: BlockDimensions::new(
                    BlockSizeValue::Length(FlowLength::px(viewport_width)),
                    BlockSizeValue::Length(FlowLength::px(viewport_height)),
                ),
                flow: boxes.initial_flow(),
                containing_flow: boxes.initial_flow(),
                ..BlockStyle::default()
            },
            Style {
                display: Display::Block,
                size: Size {
                    width: Dimension::length(viewport_width),
                    height: Dimension::length(viewport_height),
                },
                ..Style::default()
            },
            &children,
            Vec::new(),
        ),
    };

    state.text_batch.flush(text);
    state.apply_buckram_table_layout(text)?;
    text_batch::check_errors(&state.tree)?;
    let table_paint = state.table_paint_plane();
    let tables = table_paint.fragments();
    let mut settled = SettledBoxes::new();
    let mut positioned_intrinsics = HashMap::new();
    let mut to_measure = None;
    let mut rounds = 0;
    let (mut fragments, mut text_frame, laid_out, placements) = loop {
        rounds += 1;
        compute_pass(
            &mut state.tree,
            alone.zip(children.first().copied()),
            root,
            viewport,
            |_, available, _, context, line_constraints| {
                measure_inline_algorithm_node(
                    text,
                    dom,
                    styles,
                    boxes,
                    available,
                    context,
                    line_constraints,
                )
            },
        );
        text_batch::check_errors(&state.tree)?;
        if let Some(reuse) = reuse {
            reuse.note_unanswered(&state.tree);
            if reuse.has_missed() {
                return Ok(None);
            }
        }
        populate_inline_baselines(&mut state.tree);
        let mut text_frame = TextFrame::default();
        let mut fragments = FragmentTree::default();
        let mut output = FragmentOutput {
            fragments: &mut fragments,
            column: None,
        };
        collect_inline_fragments(
            &state.tree,
            boxes,
            root,
            FragmentCursor {
                origin: Point { x: 0.0, y: 0.0 },
                containing: Fragment {
                    x: 0.0,
                    y: 0.0,
                    width: viewport_width,
                    height: viewport_height,
                },
                parent: None,
            },
            &tables,
            &mut output,
            &mut text_frame,
            styles,
        )?;
        text_batch::check_errors(&state.tree)?;
        let positioned = state
            .tree
            .node_ids()
            .filter_map(|node| match state.tree.source(node).as_slice() {
                [box_id] => Some((*box_id, node)),
                _ => None,
            })
            .filter(|(box_id, _)| {
                matches!(
                    boxes[*box_id].positioning,
                    PositioningScheme::Absolute | PositioningScheme::Fixed
                ) && boxes[*box_id].display.internal_table.is_none()
            })
            .collect::<Vec<_>>();
        let (stood_in, positioned): (Vec<_>, Vec<_>) = positioned
            .into_iter()
            .partition(|(_, node)| state.tree.is_stand_in(*node));
        positioned_intrinsics.extend(positioned_intrinsic_sizes(
            &mut state.tree,
            to_measure.as_deref().unwrap_or(&positioned),
            |_, available, _, context, line_constraints| {
                measure_inline_algorithm_node(
                    text,
                    dom,
                    styles,
                    boxes,
                    available,
                    context,
                    line_constraints,
                )
            },
        ));
        text_batch::check_errors(&state.tree)?;
        if let Some(reuse) = reuse {
            let reused = stood_in.iter();
            positioned_intrinsics.extend(
                reused.filter_map(|(box_id, _)| Some((*box_id, reuse.positioned(*box_id)?))),
            );
        }
        let laid_out = reuse.map(|_| {
            let sources = state
                .tree
                .node_ids()
                .flat_map(|node| state.tree.source(node));
            (state.built_from.keys().copied())
                .chain(sources.copied())
                .chain(fragments.box_ids())
                .chain(
                    reuse
                        .iter()
                        .flat_map(|reuse| reuse.region().iter().copied()),
                )
                .collect::<HashSet<_>>()
        });
        let placements = positioned_placements(
            &fragments,
            boxes,
            styles,
            dom,
            image_sources,
            &positioned_intrinsics,
            viewport_width,
            viewport_height,
            laid_out.as_ref(),
        );
        if let Some(reuse) = reuse {
            let stood_in = stood_in.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
            for placement in placements.iter().filter(|p| stood_in.contains(&p.box_id)) {
                reuse.note_resized(placement);
            }
            if reuse.has_missed() {
                return Ok(None);
            }
        }
        let resized = settle_positioned_sizes(
            &mut state.tree,
            &positioned,
            &placements,
            &positioned_intrinsics,
            &mut settled,
        );
        if resized.nodes.is_empty() || rounds == POSITIONED_ROUNDS {
            break (fragments, text_frame, laid_out, placements);
        }
        state.format_rows_around(text, &resized.nodes)?;
        to_measure = Some(resized.to_measure);
    };
    state.verify_table_layout(|box_id| {
        fragments
            .fragments_for_box(box_id)
            .next()
            .map(|fragment| Fragment {
                x: fragment.x,
                y: fragment.y,
                width: fragment.width,
                height: fragment.height,
            })
    });
    let positioned = placements
        .iter()
        .map(|placement| {
            let replay = PositionedReplay {
                intrinsic: positioned_intrinsics.get(&placement.box_id).copied(),
                inline_size: placement.formatter_inline_size(),
            };
            (placement.box_id, replay)
        })
        .collect::<HashMap<_, _>>();
    let roundings = scroll_batch::phase!("  roundings", state.tree.node_roundings(root));
    let replay = scroll_batch::phase!(
        "  record",
        replay_plane(
            boxes,
            &mut state.tree,
            (&roundings.0, &roundings.1),
            &state.built_from,
            &positioned,
        )
    );
    let reused = match reuse {
        Some(reuse) => {
            let reused = scroll_batch::phase!(
                "  graft",
                reuse.graft(&state.tree, &roundings.0, &mut fragments)
            );
            if reuse.has_missed() {
                return Ok(None);
            }
            reused
        },
        None => Vec::new(),
    };
    let table_shadow = std::mem::take(&mut state.table_shadow);
    drop(state);
    apply_relative_positioning(
        &mut fragments,
        boxes,
        styles,
        dom,
        Some(&mut text_frame),
        PhysicalSize {
            width: viewport_width,
            height: viewport_height,
        },
        laid_out.as_ref(),
    );
    apply_absolute_and_fixed_positioning(
        &mut fragments,
        boxes,
        styles,
        dom,
        Some(&mut text_frame),
        image_sources,
        &positioned_intrinsics,
        viewport_width,
        viewport_height,
        laid_out.as_ref(),
    );
    Ok(Some(InlinePass {
        fragments,
        text_frame,
        table_paint,
        table_shadow,
        replay,
        reused,
    }))
}

/// Lays out the whole page, or one box of it by asking what it was asked before.
fn compute_pass<Measure>(
    tree: &mut AlgorithmTree<InlineMeasure, Vec<BoxId>>,
    alone: Option<(&Alone, AlgorithmNodeId)>,
    root: AlgorithmNodeId,
    (width, height): (f32, f32),
    measure: Measure,
) where
    Measure: FnMut(
        AlgorithmSize<Option<f32>>,
        AlgorithmSize<AlgorithmAvailableSpace>,
        AlgorithmNodeId,
        Option<&mut InlineMeasure>,
        Option<&FloatLineConstraints>,
    ) -> AlgorithmSize<f32>,
{
    match alone {
        Some((alone, node)) => tree.answer_again(root, node, &alone.node, alone.at, measure),
        None => tree.compute_layout_with_measure(
            root,
            AlgorithmSize::new(
                AlgorithmAvailableSpace::Definite(width),
                AlgorithmAvailableSpace::Definite(height),
            ),
            measure,
        ),
    }
}
