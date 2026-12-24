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
) -> Result<Option<crate::UsedValueContext>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let fragments = layout(dom, styles, viewport_width, viewport_height)?;
    Ok(used_context_from_layout(dom, styles, &fragments, node))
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
) -> Result<Option<crate::UsedValueContext>, LayoutError>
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
    Ok(used_context_from_layout(dom, &resolved, &fragments, node))
}

pub(crate) fn used_context_from_layout<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    node: D::NodeId,
) -> Option<crate::UsedValueContext>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let fragment = fragments.principal_fragment(node)?;
    let style = styles.get(node)?;
    if style.display == CssDisplay::Inline && !crate::box_tree::is_replaced_element(dom, node) {
        return None;
    }
    let containing_inline_size = dom.parent(node).and_then(|parent| {
        let style = styles.get(parent)?;
        let fragment = fragments.get(parent)?;
        Some(content_box_size(style, fragment).0)
    });
    Some(crate::UsedValueContext {
        border_box: (fragment.width, fragment.height),
        edges: fragment_edges(style, fragment),
        containing_inline_size,
        grid: fragments.grid_geometry(node).cloned(),
    })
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
    let (viewport_width, viewport_height) = viewport_size;
    let boxes = GeneratedBoxTree::from_dom(dom, styles);
    let atomic = layout_atomic_subtrees(
        dom,
        styles,
        &boxes,
        viewport_width,
        viewport_height,
        &AtomicPass::Contribution,
        text,
        image_sources,
        None,
    )?;
    let mut fragments = layout_inline_groups(
        dom,
        styles,
        boxes,
        viewport_size,
        text,
        &atomic,
        image_sources,
    )?;
    let bases = basis_sensitive_roots(
        styles,
        fragments.boxes(),
        fragments.fragments(),
        &atomic,
        viewport_size,
    );
    if !bases.is_empty() {
        let boxes = GeneratedBoxTree::from_dom(dom, styles);
        let contributions = bases
            .keys()
            .filter_map(|root| {
                atomic.get(*root).map(|fragment| {
                    let inline = if boxes.containing_flow(*root).is_horizontal() {
                        fragment.width
                    } else {
                        fragment.height
                    };
                    (*root, inline)
                })
            })
            .collect();
        let atomic = layout_atomic_subtrees(
            dom,
            styles,
            &boxes,
            viewport_width,
            viewport_height,
            &AtomicPass::Basis {
                bases: &bases,
                contributions: &contributions,
            },
            text,
            image_sources,
            None,
        )?;
        fragments = layout_inline_groups(
            dom,
            styles,
            boxes,
            viewport_size,
            text,
            &atomic,
            image_sources,
        )?;
        debug_assert_bases_held(styles, &fragments, &bases, viewport_size);
        #[cfg(test)]
        note_basis_pass();
    }
    fragments.prepare_atomic_inline_text(dom, styles, text, None);
    Ok(fragments)
}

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
    let mut state = BuildState {
        dom,
        styles,
        boxes: &boxes,
        tree: {
            let mut tree = AlgorithmTree::new();
            tree.set_calc_resolver(resolve_taffy_calc);
            tree
        },
        image_sources,
        text: None,
        table_shadow: TableShadowLedger::default(),
        pending_tables: Vec::new(),
        contribution_root: None,
        width_override: None,
        measuring_root: None,
        pending_text: Vec::new(),
    };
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

    state.prepare_text_measures()?;
    state.apply_buckram_table_layout();
    state.tree.compute_layout_with_measure(
        root,
        AlgorithmSize::new(
            AlgorithmAvailableSpace::Definite(viewport_width),
            AlgorithmAvailableSpace::Definite(viewport_height),
        ),
        |known, available, _, context, _| measure_text_algorithm_node(known, available, context),
    );
    let (buckram_blocks, taffy_blocks) = state.tree.block_algorithm_counts();
    let backend_sizing_blocks = state
        .tree
        .block_deferral_count(BlockDeferral::BackendSizingMode);
    let table_paint = state.table_paint_plane();
    let tables = table_paint.fragments();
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
    state.collect_out_of_flow_table_parts(&mut fragments, &tables)?;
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
    let positioned_intrinsics = positioned_intrinsic_sizes(
        &mut state.tree,
        &positioned,
        |known, available, _, context, _| measure_text_algorithm_node(known, available, context),
    );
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
    if apply_admitted_positioned_inline_sizes(
        &mut state.tree,
        &positioned,
        &placements,
        &positioned_intrinsics,
    ) {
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
        fragments = FragmentTree::default();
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
        state.collect_out_of_flow_table_parts(&mut fragments, &tables)?;
    }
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
        BlockAlgorithmCounts {
            buckram: buckram_blocks,
            taffy: taffy_blocks,
            backend_sizing: backend_sizing_blocks,
        },
        table_paint,
        table_shadow,
    ))
}

fn atomic_build_state<'a, D>(
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    boxes: &'a GeneratedBoxTree<D::NodeId>,
    image_sources: &'a dyn crate::ImageSourceLookup,
    text: &'a mut TextSystem,
    contribution_root: Option<D::NodeId>,
    width_override: Option<(D::NodeId, f32)>,
) -> BuildState<'a, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    BuildState {
        dom,
        styles,
        boxes,
        tree: {
            let mut tree = AlgorithmTree::new();
            tree.set_calc_resolver(resolve_taffy_calc);
            tree
        },
        image_sources,
        text: Some(text),
        table_shadow: TableShadowLedger::default(),
        pending_tables: Vec::new(),
        contribution_root,
        width_override,
        measuring_root: None,
        pending_text: Vec::new(),
    }
}

pub(in crate::layout) fn layout_atomic_subtrees<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: &GeneratedBoxTree<D::NodeId>,
    viewport_width: f32,
    viewport_height: f32,
    pass: &AtomicPass<'_>,
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
    only: Option<&HashSet<BoxId>>,
) -> Result<AtomicLayoutPlane, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let roots = boxes
        .iter()
        .filter(|(box_id, _)| only.is_none_or(|only| only.contains(box_id)))
        .filter_map(|(box_id, css_box)| {
            if generated_image::is_generated_image(css_box) {
                return (css_box.display.outside == Some(DisplayOutside::Inline)).then_some(box_id);
            }
            let BoxOrigin::Element(node) = css_box.origin else {
                return None;
            };
            if boxes.principal_box(node) != Some(box_id)
                || css_box.display.outside != Some(DisplayOutside::Inline)
                || !is_atomic_inline_box(dom, styles, node)
            {
                return None;
            }
            if has_atomic_inline_ancestor(dom, styles, boxes, node) {
                return None;
            }
            if css_box.display.internal_table == Some(InternalTableRole::Grid)
                && let Some(wrapper) = css_box.parent().filter(|parent| {
                    boxes[*parent].display.internal_table == Some(InternalTableRole::Wrapper)
                })
            {
                return Some(wrapper);
            }
            Some(box_id)
        })
        .collect::<Vec<_>>();
    let mut plane = AtomicLayoutPlane::default();

    for box_id in roots {
        let basis = match pass {
            AtomicPass::Contribution => None,
            AtomicPass::Basis { bases, .. } => bases.get(&box_id).copied(),
        };
        let (basis_width, basis_height) = basis
            .map_or((viewport_width, Some(viewport_height)), |basis| {
                (basis.width, basis.height)
            });
        let contribution_root = match (basis, boxes[box_id].origin) {
            (None, BoxOrigin::Element(node)) => Some(node),
            _ => None,
        };
        let mut state = atomic_build_state(
            dom,
            styles,
            boxes,
            image_sources,
            text,
            contribution_root,
            None,
        );
        let mut built = state.build_box(box_id, None, 16.0, (Some(basis_width), basis_height))?;
        state.prepare_text_measures()?;
        if let (Some(root), BoxOrigin::Element(node)) = (built, boxes[box_id].origin)
            && let Some(width) = fallback_shrink_to_fit_width(&mut state, root, node, basis_width)
        {
            drop(state);
            state = atomic_build_state(
                dom,
                styles,
                boxes,
                image_sources,
                text,
                contribution_root,
                Some((node, width)),
            );
            built = state.build_box(box_id, None, 16.0, (Some(basis_width), basis_height))?;
            state.prepare_text_measures()?;
        }
        plane
            .table_shadow
            .merge_deferred(std::mem::take(&mut state.table_shadow));
        let Some(atomic_root) = built else {
            state.apply_buckram_table_layout();
            plane
                .table_shadow
                .merge_deferred(std::mem::take(&mut state.table_shadow));
            continue;
        };
        let replaced_atomic_root = generated_image::is_generated_image(&boxes[box_id])
            || matches!(
                boxes[box_id].origin,
                BoxOrigin::Element(node) if is_replaced_element(dom, node)
            );
        let root = if (state.tree.uses_intrinsic_shrink_to_fit(atomic_root) || basis.is_some())
            && !replaced_atomic_root
        {
            state.tree.new_with_children_and_block_style(
                AlgorithmKind::Block,
                BlockStyle {
                    size: BlockDimensions::new(
                        BlockSizeValue::Length(FlowLength::px(basis_width)),
                        basis_height.map_or(BlockSizeValue::Auto, |height| {
                            BlockSizeValue::Length(FlowLength::px(height))
                        }),
                    ),
                    flow: state.tree.block_style(atomic_root).containing_flow,
                    containing_flow: state.tree.block_style(atomic_root).containing_flow,
                    ..BlockStyle::default()
                },
                Style {
                    display: Display::Block,
                    size: Size {
                        width: Dimension::length(basis_width),
                        height: basis_height.map_or(Dimension::auto(), Dimension::length),
                    },
                    ..Style::default()
                },
                &[atomic_root],
                None,
            )
        } else {
            atomic_root
        };
        state.apply_buckram_table_layout();
        if let Some(intrinsic) = state.pending_tables.iter().find_map(|pending| {
            (pending.grid.wrapper == Some(box_id))
                .then_some(pending.assigned.as_ref()?.intrinsic_sizes)
        }) {
            plane.intrinsic_inline.insert(box_id, intrinsic);
        }
        if let AtomicPass::Basis { contributions, .. } = pass
            && let Some(width) = contributions.get(&box_id)
            && let Some(contribution) = IntrinsicSizes::new(*width, *width)
        {
            plane.intrinsic_inline.entry(box_id).or_insert(contribution);
        }
        let basis_block_size = basis_height.map_or(
            AlgorithmAvailableSpace::MaxContent,
            AlgorithmAvailableSpace::Definite,
        );
        let available = if replaced_atomic_root {
            AlgorithmSize::new(
                AlgorithmAvailableSpace::MaxContent,
                AlgorithmAvailableSpace::MaxContent,
            )
        } else {
            AlgorithmSize::new(
                AlgorithmAvailableSpace::Definite(basis_width),
                basis_block_size,
            )
        };
        let mut text_system = state.text.take();
        let mut text_error = None;
        state.tree.compute_layout_with_measure(
            root,
            available,
            |known, available, _, context, _| {
                let Some(context) = context else {
                    return AlgorithmSize::new(0.0, 0.0);
                };
                measure_text_leaf(known, available, context, |context, inline| {
                    match wrapped_text_height(context, inline, text_system.as_deref_mut(), dom) {
                        Ok(height) => height,
                        Err(error) => {
                            text_error = Some(error);
                            context.height
                        },
                    }
                })
            },
        );
        state.text = text_system;
        if let Some(error) = text_error {
            return Err(error);
        }

        let table_paint = state.table_paint_plane();
        let tables = table_paint.fragments();
        let mut fragments = Vec::new();
        collect_atomic_fragments(&state.tree, root, Point { x: 0.0, y: 0.0 }, &mut fragments);
        let Some(root_rect) = fragments
            .iter()
            .find_map(|candidate| (candidate.box_id == box_id).then_some(candidate.fragment))
        else {
            state.verify_table_layout(|needle| {
                fragments
                    .iter()
                    .find(|candidate| candidate.box_id == needle)
                    .map(|candidate| candidate.fragment)
            });
            plane
                .table_shadow
                .merge_deferred(std::mem::take(&mut state.table_shadow));
            continue;
        };
        if let BoxOrigin::Element(node) = boxes[box_id].origin
            && !replaced_atomic_root
            && boxes[box_id].display.internal_table.is_none()
            && let Some(computed) = styles.get(node)
        {
            let font_size = crate::paint::used_font_size(computed);
            let control = state.text.as_deref_mut().and_then(|text| {
                form_control_baseline(
                    dom,
                    node,
                    computed,
                    font_size,
                    basis_width,
                    root_rect.height,
                    text.line_box(&ComputedValues {
                        writing_mode: livery::values::WritingMode::HorizontalTb,
                        ..computed.clone()
                    }),
                )
            });
            let baseline = match control {
                Some(ControlBaseline::Line(baseline)) => Some(baseline),
                Some(ControlBaseline::BottomEdge) => None,
                control => {
                    let visible =
                        |overflow| matches!(overflow, CssOverflow::Visible | CssOverflow::Clip);
                    (matches!(control, Some(ControlBaseline::Content))
                        || (visible(computed.overflow_x) && visible(computed.overflow_y)))
                    .then(|| {
                        feed_line_baselines(&mut state.tree, atomic_root, false, text_baselines)
                    })
                    .filter(|lines| *lines)
                    .and_then(|_| state.tree.baselines(atomic_root).last)
                },
            };
            if let Some(baseline) = baseline.filter(|baseline| baseline.is_finite()) {
                plane.inline_baselines.insert(box_id, baseline);
            }
        }
        for pending in &state.pending_tables {
            let Some(wrapper) = pending.grid.wrapper else {
                continue;
            };
            let Some(grid_rect) = fragments.iter().find_map(|candidate| {
                (candidate.box_id == pending.grid.grid).then_some(candidate.fragment)
            }) else {
                continue;
            };
            let Some(first) = state.tree.baselines(pending.table_node).first else {
                continue;
            };
            let baseline = grid_rect.y - root_rect.y + first;
            if baseline.is_finite() && baseline >= 0.0 {
                plane.inline_baselines.insert(wrapper, baseline);
            }
        }
        state.verify_table_layout(|needle| {
            fragments
                .iter()
                .find(|candidate| candidate.box_id == needle)
                .map(|candidate| candidate.fragment)
        });
        plane
            .table_shadow
            .merge_deferred(std::mem::take(&mut state.table_shadow));
        plane.table_paint.merge(table_paint);
        for candidate in &mut fragments {
            candidate.fragment.x -= root_rect.x;
            candidate.fragment.y -= root_rect.y;
            plane.fragments.insert(candidate.box_id, candidate.fragment);
        }
        plane.subtrees.push(AtomicSubtree {
            root: box_id,
            fragments,
            tables,
            grids: super::grid_geometry::collect(&state.tree, root),
        });
    }
    Ok(plane)
}

pub(in crate::layout) fn collect_atomic_fragments(
    tree: &AlgorithmTree<TextMeasure, Option<BoxId>>,
    node: AlgorithmNodeId,
    parent_origin: Point<f32>,
    output: &mut Vec<AtomicFragment>,
) {
    let computed = tree.unrounded_layout(node);
    let static_computed = tree.static_layout(node);
    let origin = Point {
        x: parent_origin.x + computed.x,
        y: parent_origin.y + computed.y,
    };
    if let Some(box_id) = *tree.source(node) {
        output.push(AtomicFragment {
            box_id,
            fragment: Fragment {
                x: origin.x,
                y: origin.y,
                width: computed.width,
                height: computed.height,
            },
            static_fragment: Fragment {
                x: static_computed.x,
                y: static_computed.y,
                width: static_computed.width,
                height: static_computed.height,
            },
            containing_block_area: tree.grid_positioned_area(node),
            used_margins: tree.used_margins(node),
            used_padding: tree.used_padding(node),
        });
    }
    for child in tree.children(node) {
        collect_atomic_fragments(tree, *child, origin, output);
    }
}

pub(in crate::layout) fn merge_atomic_subtrees<Id>(
    atomic: &AtomicLayoutPlane,
    boxes: &GeneratedBoxTree<Id>,
    fragments: &mut FragmentTree,
) where
    Id: Copy + Eq + Hash,
{
    for subtree in &atomic.subtrees {
        for (box_id, geometry) in &subtree.grids {
            fragments.record_grid_geometry(*box_id, geometry.clone());
        }
        let Some(root_id) = fragments
            .fragment_ids_for_box(subtree.root)
            .first()
            .copied()
        else {
            continue;
        };
        let Some(root_fragment) = fragments.get(root_id) else {
            continue;
        };
        let final_root = root_fragment.physical_rect();
        let own = subtree
            .fragments
            .iter()
            .find(|candidate| candidate.box_id == subtree.root);
        let local_root = own.map(|own| own.fragment).unwrap_or_default();
        let offset = (final_root.x - local_root.x, final_root.y - local_root.y);
        if let Some(own) = own {
            fragments.record_used_edges(root_id, own.used_margins, own.used_padding);
        }

        let grids = subtree.tables.keys().copied().collect::<HashSet<_>>();
        for atomic_fragment in &subtree.fragments {
            let box_id = atomic_fragment.box_id;
            let mut parent = boxes[box_id].parent();
            let mut inside_grid = false;
            while let Some(ancestor) = parent {
                if grids.contains(&ancestor) {
                    inside_grid = true;
                    break;
                }
                parent = boxes[ancestor].parent();
            }
            if inside_grid && !grids.contains(&box_id) {
                continue;
            }
            append_atomic_fragment(
                boxes,
                fragments,
                subtree.root,
                root_id,
                offset,
                *atomic_fragment,
            );
        }

        for (grid, emitted) in &subtree.tables {
            let Some(grid_id) = fragments.fragment_ids_for_box(*grid).first().copied() else {
                continue;
            };
            let Some(grid_fragment) = fragments.get(grid_id) else {
                continue;
            };
            let origin = Point {
                x: grid_fragment.x,
                y: grid_fragment.y,
            };
            let mut output = FragmentOutput {
                fragments,
                column: None,
            };
            commit_table_structure(emitted, origin, grid_id, boxes, &mut output);
        }

        for atomic_fragment in &subtree.fragments {
            append_atomic_fragment(
                boxes,
                fragments,
                subtree.root,
                root_id,
                offset,
                *atomic_fragment,
            );
        }
    }
}

pub(in crate::layout) fn append_atomic_fragment<Id>(
    boxes: &GeneratedBoxTree<Id>,
    fragments: &mut FragmentTree,
    root_box: BoxId,
    root_id: FragmentId,
    offset: (f32, f32),
    atomic_fragment: AtomicFragment,
) where
    Id: Copy + Eq + Hash,
{
    let box_id = atomic_fragment.box_id;
    if box_id == root_box {
        return;
    }
    let existing = fragments.fragment_ids_for_box(box_id).first().copied();
    let rect = Fragment {
        x: atomic_fragment.fragment.x + offset.0,
        y: atomic_fragment.fragment.y + offset.1,
        width: atomic_fragment.fragment.width,
        height: atomic_fragment.fragment.height,
    };
    let parent = boxes[box_id]
        .parent()
        .and_then(|parent_box| fragments.fragment_ids_for_box(parent_box).last().copied())
        .or(Some(root_id));
    let output = FragmentOutput {
        fragments,
        column: None,
    };
    let static_position = static_position_record(
        boxes,
        box_id,
        parent,
        LogicalRect::from_horizontal_physical(atomic_fragment.static_fragment),
        atomic_fragment.containing_block_area,
        output.fragments,
    );
    if let Some(existing) = existing {
        output.fragments.reconcile_parent(existing, parent);
        if let Some(position) = static_position {
            output.fragments.reconcile_static_position(position);
        }
        return;
    }
    if let Some(position) = static_position {
        output.fragments.record_static_position(position);
    }
    output.fragments.push(
        TreeFragment::from_horizontal_physical(box_id, rect)
            .with_baselines(Baselines::synthesized_from_block_end(rect.height))
            .with_used_margins(atomic_fragment.used_margins)
            .with_used_padding(atomic_fragment.used_padding),
        parent,
        parent,
    );
}

pub(in crate::layout) fn layout_inline_groups<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    boxes: GeneratedBoxTree<D::NodeId>,
    viewport: (f32, f32),
    text: &mut TextSystem,
    atomic: &AtomicLayoutPlane,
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
        atomic,
        image_sources,
        None,
    )?
    .ok_or_else(|| LayoutError::retained_state("a full pass reuses nothing"))?;
    let mut layout = LiveryLayout::new(
        viewport,
        LayoutResult::new(boxes.into_tree(), pass.fragments),
        Some(pass.text_frame),
        pass.block_algorithms,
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
    pub(in crate::layout) block_algorithms: BlockAlgorithmCounts,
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
    atomic: &AtomicLayoutPlane,
    image_sources: &dyn crate::ImageSourceLookup,
    reuse: Option<&Reuse<'_>>,
) -> Result<Option<InlinePass<D::NodeId>>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let (viewport_width, viewport_height) = viewport;
    let mut state = InlineBuildState {
        dom,
        styles,
        boxes: boxes,
        atomic,
        text_batch: text_batch::TextBatch::new(text.shaping_options().record_timings),
        tree: {
            let mut tree = AlgorithmTree::new();
            tree.set_calc_resolver(resolve_taffy_calc);
            tree
        },
        image_sources,
        table_shadow: TableShadowLedger::default(),
        pending_tables: Vec::new(),
        pending_table_handoff: None,
        reuse,
        built_from: HashMap::new(),
    };
    state.tree.record_answers();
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

    state
        .text_batch
        .flush::<D>(text, state.atomic, &mut state.tree)?;
    state.apply_buckram_table_layout(text)?;
    text_batch::check_errors(&state.tree)?;
    let mut intrinsic_sizes = IntrinsicSizeCache::default();
    compute_pass(
        &mut state.tree,
        alone.zip(children.first().copied()),
        root,
        viewport,
        |known, available, _, context, line_constraints| {
            measure_inline_algorithm_node(
                text,
                dom,
                styles,
                boxes,
                atomic,
                &mut intrinsic_sizes,
                known,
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
    let (buckram_blocks, taffy_blocks) = state.tree.block_algorithm_counts();
    let backend_sizing_blocks = state
        .tree
        .block_deferral_count(BlockDeferral::BackendSizingMode);
    let mut table_paint = state.table_paint_plane();
    let tables = table_paint.fragments();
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
    state.collect_out_of_flow_table_parts(
        text,
        &mut fragments,
        &tables,
        &mut text_frame,
        &mut intrinsic_sizes,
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
    let mut positioned_intrinsics = {
        let InlineBuildState {
            tree,
            dom,
            styles,
            boxes,
            atomic,
            ..
        } = &mut state;
        positioned_intrinsic_sizes(
            tree,
            &positioned,
            |known, available, _, context, line_constraints| {
                measure_inline_algorithm_node(
                    text,
                    *dom,
                    *styles,
                    *boxes,
                    atomic,
                    &mut intrinsic_sizes,
                    known,
                    available,
                    context,
                    line_constraints,
                )
            },
        )
    };
    text_batch::check_errors(&state.tree)?;
    let laid_out = reuse.map(|_| {
        let sources = state.tree.node_ids().flat_map(|node| state.tree.source(node));
        (state.built_from.keys().copied())
            .chain(sources.copied())
            .chain(fragments.box_ids())
            .chain(reuse.iter().flat_map(|reuse| reuse.region().iter().copied()))
            .collect::<HashSet<_>>()
    });
    if let Some(reuse) = reuse {
        positioned_intrinsics.extend(
            stood_in
                .iter()
                .filter_map(|(box_id, _)| Some((*box_id, reuse.positioned(*box_id)?))),
        );
    }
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
    if apply_admitted_positioned_inline_sizes(
        &mut state.tree,
        &positioned,
        &placements,
        &positioned_intrinsics,
    ) {
        compute_pass(
            &mut state.tree,
            alone.zip(children.first().copied()),
            root,
            viewport,
            |known, available, _, context, line_constraints| {
                measure_inline_algorithm_node(
                    text,
                    dom,
                    styles,
                    boxes,
                    atomic,
                    &mut intrinsic_sizes,
                    known,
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
        fragments = FragmentTree::default();
        text_frame = TextFrame::default();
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
        state.collect_out_of_flow_table_parts(
            text,
            &mut fragments,
            &tables,
            &mut text_frame,
            &mut intrinsic_sizes,
        )?;
        text_batch::check_errors(&state.tree)?;
    }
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
    let mut table_shadow = std::mem::take(&mut state.table_shadow);
    table_shadow.merge_deferred(atomic.table_shadow.clone());
    drop(state);
    merge_atomic_subtrees(atomic, boxes, &mut fragments);
    table_paint.merge(atomic.table_paint.clone());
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
        block_algorithms: BlockAlgorithmCounts {
            buckram: buckram_blocks,
            taffy: taffy_blocks,
            backend_sizing: backend_sizing_blocks,
        },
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
