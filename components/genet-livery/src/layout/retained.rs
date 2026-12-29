use super::*;

#[expect(
    clippy::too_many_arguments,
    reason = "one formatting attempt borrows the current and previous layout inputs"
)]
pub(crate) fn layout_retained_formatting_root<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    previous_styles: &StylePlane<D::NodeId>,
    previous: &LiveryLayout<D::NodeId>,
    box_tree: &mut Option<GeneratedBoxTree<D::NodeId>>,
    reuse_boxes: bool,
    node: D::NodeId,
    text: &mut TextSystem,
    image_sources: &dyn crate::ImageSourceLookup,
    formatted_fragments: &mut usize,
) -> Result<RetainedRootFormatting<D::NodeId>, LayoutError>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if styles.get(node) != previous_styles.get(node) {
        return Ok(RetainedRootFormatting::Unsupported);
    }

    let boxes = box_tree.get_or_insert_with(|| GeneratedBoxTree::from_dom(dom, styles));
    let Some(root_box) = retained_root_box(boxes, node) else {
        return Ok(RetainedRootFormatting::PromoteParent);
    };
    if boxes[root_box].formatting_context == Some(FormattingContextKind::Inline)
        && ((!std::ptr::eq(styles, previous_styles) && styles != previous_styles)
            || !styles.get(node).is_some_and(|style| {
                boxes[root_box].positioning == PositioningScheme::Absolute
                    || boxes[root_box].display.inside == Some(DisplayInside::FlowRoot)
                    || [style.overflow_x, style.overflow_y].iter().any(|overflow| {
                        matches!(
                            overflow,
                            CssOverflow::Hidden | CssOverflow::Auto | CssOverflow::Scroll
                        )
                    })
            }))
    {
        return Ok(RetainedRootFormatting::PromoteParent);
    }
    let table_root = boxes[root_box].display.internal_table == Some(InternalTableRole::Wrapper);
    let depends_on_changed_contents =
        std::iter::successors(Some(root_box), |id| boxes[*id].parent())
            .filter(|id| !boxes[*id].positioning.is_in_flow())
            .any(|id| {
                let css_box = &boxes[id];
                styles.of_box(css_box).is_some_and(|style| {
                    let (size, limits, insets) = if css_box.flow.is_horizontal() {
                        (
                            style.width,
                            [style.min_width, style.max_width],
                            [&style.left, &style.right],
                        )
                    } else {
                        (
                            style.height,
                            [style.min_height, style.max_height],
                            [&style.top, &style.bottom],
                        )
                    };
                    let shrink_to_fit = size == CssSize::Auto && insets.contains(&&Inset::Auto);
                    let content_sized = |size| {
                        !matches!(
                            size,
                            CssSize::Auto | CssSize::None | CssSize::Value(_) | CssSize::Stretch
                        )
                    };
                    shrink_to_fit || content_sized(size) || limits.into_iter().any(content_sized)
                })
            });
    if depends_on_changed_contents {
        return Ok(RetainedRootFormatting::Unsupported);
    }
    let supported = if table_root {
        supports_retained_table_root_formatting(boxes, root_box)
    } else {
        supports_retained_root_formatting(boxes, root_box)
    };
    if !supported || !retained_ancestor_styles_unchanged(boxes, styles, previous_styles, root_box) {
        return Ok(RetainedRootFormatting::Unsupported);
    }
    let (all_horizontal, mixed_axes) = flow_axes_around_root(boxes, root_box);
    let in_flow = table_root || boxes[root_box].positioning == PositioningScheme::Static;
    if !(all_horizontal && in_flow)
        && (table_root || !root_sizes_itself(boxes, styles, node, root_box, mixed_axes))
    {
        return Ok(if all_horizontal {
            RetainedRootFormatting::Unsupported
        } else {
            RetainedRootFormatting::PromoteParent
        });
    }

    let previous_boxes: &buckram::CssBoxTree<_> =
        if reuse_boxes { boxes } else { previous.boxes() };
    let Some(previous_root_box) = retained_root_box(previous_boxes, node) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let [previous_root] = previous.fragments().fragment_ids_for_box(previous_root_box) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let Some(previous_root_fragment) = previous.fragments().get(*previous_root) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let Some(parent_box) = previous_boxes[previous_root_box].parent() else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let Some(parent_node) = previous_boxes.origin_node(parent_box) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let Some(parent_style) = previous_styles.get(parent_node) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let Some(parent_fragment) = previous_root_fragment
        .parent()
        .and_then(|parent| previous.fragments().get(parent))
    else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let containing_size = content_box_size(parent_style, parent_fragment);
    if !containing_size.0.is_finite()
        || !containing_size.1.is_finite()
        || containing_size.0 < 0.0
        || containing_size.1 < 0.0
    {
        return Ok(RetainedRootFormatting::Unsupported);
    }

    let mut state = InlineBuildState::new(dom, styles, boxes, text, image_sources, None);
    state.set_viewport(previous.viewport);
    let parent_font_size = inherited_font_size(boxes, styles, root_box);
    let Some(formatted_root) = state.build_box(
        root_box,
        None,
        parent_font_size,
        (Some(containing_size.0), Some(containing_size.1)),
    )?
    else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    if styles.html_quirks_layout && state.tree.has_quirks_sizing_queries() {
        return Ok(RetainedRootFormatting::Unsupported);
    }
    let formatter_root = state.tree.new_with_children_and_block_style(
        AlgorithmKind::Block,
        BlockStyle {
            size: BlockDimensions::new(
                BlockSizeValue::Length(FlowLength::px(containing_size.0)),
                BlockSizeValue::Length(FlowLength::px(containing_size.1)),
            ),
            ..BlockStyle::default()
        },
        Style {
            display: Display::Block,
            size: Size {
                width: Dimension::length(containing_size.0),
                height: Dimension::length(containing_size.1),
            },
            ..Style::default()
        },
        &[formatted_root],
        Vec::new(),
    );
    state.text_batch.flush(text);
    state.prepare_tables();
    text_batch::check_errors(&state.tree)?;
    state.tree.compute_layout_with_measure(
        formatter_root,
        AlgorithmSize::new(
            AlgorithmAvailableSpace::Definite(containing_size.0),
            AlgorithmAvailableSpace::Definite(containing_size.1),
        ),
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
    populate_inline_baselines(&mut state.tree);
    let mut fragments = FragmentTree::default();
    let mut text_frame = TextFrame::default();
    let mut output = FragmentOutput {
        fragments: &mut fragments,
        column: None,
    };
    let table_paint = state.table_paint_plane();
    let tables = table_paint.fragments();
    collect_inline_fragments(
        &state.tree,
        boxes,
        formatter_root,
        FragmentCursor {
            origin: Point { x: 0.0, y: 0.0 },
            containing: Fragment {
                x: 0.0,
                y: 0.0,
                width: containing_size.0,
                height: containing_size.1,
            },
            parent: None,
        },
        &tables,
        &mut output,
        &mut text_frame,
        styles,
    )?;
    *formatted_fragments += fragments.len();
    let [local_root] = fragments.fragment_ids_for_box(root_box) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let Some(local_root_fragment) = fragments.get(*local_root) else {
        return Ok(RetainedRootFormatting::Unsupported);
    };
    let local_rect = local_root_fragment.physical_rect();
    let retained_rect = previous_root_fragment.physical_rect();
    if !same_retained_root_size(local_rect, retained_rect) {
        return Ok(RetainedRootFormatting::PromoteParent);
    }
    let offset = PhysicalOffset {
        x: retained_rect.x - local_rect.x,
        y: retained_rect.y - local_rect.y,
    };
    fragments.translate_subtree(*local_root, offset);
    text_frame.translate_subtree(dom, node, (offset.x, offset.y));
    fragments.flush_overflow();
    drop(state);

    let boxes = box_tree
        .take()
        .expect("formatted with the current box tree");
    let mut fresh = LiveryLayout::new(
        previous.viewport,
        LayoutResult::new(boxes.into_tree(), fragments),
        Some(text_frame),
        table_paint,
    );
    fresh.prepare_text_controls(dom, styles, text, node, None);
    Ok(RetainedRootFormatting::Formatted(Box::new(fresh)))
}

pub(in crate::layout) fn supports_retained_root_formatting<Id>(
    boxes: &GeneratedBoxTree<Id>,
    root: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    fn visit<Id>(
        boxes: &GeneratedBoxTree<Id>,
        root: BoxId,
        box_id: BoxId,
        marker_owner: Option<Id>,
    ) -> bool
    where
        Id: Copy + Eq + Hash,
    {
        let css_box = &boxes[box_id];
        let marker = matches!(
            css_box.origin,
            BoxOrigin::Pseudo { owner, pseudo: buckram::PseudoElement::Marker } if Some(owner) == marker_owner
        );
        if !marker
            && !matches!(
                css_box.origin,
                BoxOrigin::Element(_) | BoxOrigin::Text(_) | BoxOrigin::Anonymous { .. }
            )
        {
            return false;
        }
        if css_box.positioning != PositioningScheme::Static && box_id != root {
            return false;
        }
        if css_box.float != FloatSide::None {
            return false;
        }
        if css_box.display.outside == Some(DisplayOutside::Inline)
            && !marker
            && !matches!(css_box.origin, BoxOrigin::Text(_))
        {
            return false;
        }
        if css_box.display.internal_table.is_some() {
            return false;
        }
        css_box
            .children()
            .iter()
            .copied()
            .all(|child| visit(boxes, root, child, marker_owner))
    }

    let marker_owner = if boxes[root].display.list_item {
        boxes.origin_node(root)
    } else {
        None
    };
    visit(boxes, root, root, marker_owner)
}

fn flow_axes_around_root<Id>(boxes: &GeneratedBoxTree<Id>, root: BoxId) -> (bool, bool)
where
    Id: Copy + Eq + Hash,
{
    let horizontal = |id: BoxId| boxes[id].flow.is_horizontal();
    let mut mixed_axes = false;
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        mixed_axes |= horizontal(id) != horizontal(root);
        pending.extend_from_slice(boxes[id].children());
    }
    let all_horizontal =
        !mixed_axes && horizontal(root) && boxes[root].parent().is_none_or(horizontal);
    (all_horizontal, mixed_axes)
}

fn root_sizes_itself<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    node: Id,
    root: BoxId,
    mixed_axes: bool,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let fixed = |value: &CssLengthPercentage| {
        matches!(
            value,
            CssLengthPercentage::Zero | CssLengthPercentage::Length(_)
        )
    };
    let sized = |size: &CssSize| matches!(size, CssSize::Value(value) if fixed(value));
    let limit = |size: &CssSize| matches!(size, CssSize::Auto | CssSize::None) || sized(size);
    let positioning = boxes[root].positioning;
    matches!(
        positioning,
        PositioningScheme::Static | PositioningScheme::Absolute
    ) && styles.get(node).is_some_and(|style| {
        let (inline_size, block_size, block_insets) = if boxes[root].flow.is_horizontal() {
            (&style.width, &style.height, [&style.top, &style.bottom])
        } else {
            (&style.height, &style.width, [&style.left, &style.right])
        };
        let block_size_is_free = positioning == PositioningScheme::Static
            || block_insets
                .into_iter()
                .any(|inset| matches!(inset, Inset::Auto));
        sized(inline_size)
            && (sized(block_size)
                || !mixed_axes && block_size_is_free && matches!(block_size, CssSize::Auto))
            && [
                &style.min_width,
                &style.max_width,
                &style.min_height,
                &style.max_height,
            ]
            .into_iter()
            .all(limit)
            && [
                &style.padding_top.0,
                &style.padding_right.0,
                &style.padding_bottom.0,
                &style.padding_left.0,
            ]
            .into_iter()
            .all(fixed)
    })
}

pub(in crate::layout) fn retained_root_box<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    node: Id,
) -> Option<BoxId>
where
    Id: Copy + Eq + Hash,
{
    let principal = boxes.principal_box(node)?;
    if boxes[principal].display.internal_table == Some(InternalTableRole::Grid) {
        let wrapper = boxes[principal].parent()?;
        (boxes[wrapper].display.internal_table == Some(InternalTableRole::Wrapper))
            .then_some(wrapper)
    } else if matches!(
        boxes[principal].formatting_context,
        Some(
            FormattingContextKind::Block
                | FormattingContextKind::Flex
                | FormattingContextKind::Grid
        )
    ) {
        Some(principal)
    } else if boxes[principal].formatting_context == Some(FormattingContextKind::Inline)
        && boxes[principal].display.outside == Some(DisplayOutside::Block)
        && matches!(
            boxes[principal].display.inside,
            Some(DisplayInside::Flow | DisplayInside::FlowRoot)
        )
        && (boxes[principal].positioning == PositioningScheme::Absolute
            || boxes[principal].parent().is_some_and(|parent| {
                boxes[parent].formatting_context == Some(FormattingContextKind::Block)
            }))
    {
        Some(principal)
    } else {
        None
    }
}

pub(crate) fn retained_table_owner<Id>(boxes: &buckram::CssBoxTree<Id>, node: Id) -> Option<Id>
where
    Id: Copy + Eq + Hash,
{
    for source in boxes.boxes_for_node(node) {
        let mut current = Some(*source);
        while let Some(box_id) = current {
            if boxes[box_id].display.internal_table == Some(InternalTableRole::Grid)
                && let BoxOrigin::Element(owner) = boxes[box_id].origin
            {
                return Some(owner);
            }
            current = boxes[box_id].parent();
        }
    }
    None
}

pub(in crate::layout) fn box_is_descendant_of<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    box_id: BoxId,
    root: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut current = Some(box_id);
    while let Some(box_id) = current {
        if box_id == root {
            return true;
        }
        current = boxes[box_id].parent();
    }
    false
}

pub(in crate::layout) fn box_subtree_has_fixed<Id>(
    boxes: &buckram::CssBoxTree<Id>,
    root: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut pending = boxes[root].children().to_vec();
    while let Some(box_id) = pending.pop() {
        if boxes[box_id].positioning == PositioningScheme::Fixed {
            return true;
        }
        pending.extend_from_slice(boxes[box_id].children());
    }
    false
}

pub(in crate::layout) fn supports_retained_table_root_formatting<Id>(
    boxes: &GeneratedBoxTree<Id>,
    root: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    fn visit<Id>(boxes: &GeneratedBoxTree<Id>, box_id: BoxId, root: BoxId) -> bool
    where
        Id: Copy + Eq + Hash,
    {
        let css_box = &boxes[box_id];
        if !matches!(
            css_box.origin,
            BoxOrigin::Element(_) | BoxOrigin::Text(_) | BoxOrigin::Anonymous { .. }
        ) || css_box.positioning != PositioningScheme::Static
            || css_box.float != FloatSide::None
            || (css_box.display.outside == Some(DisplayOutside::Inline)
                && !matches!(css_box.origin, BoxOrigin::Text(_)))
        {
            return false;
        }
        if box_id != root && css_box.display.internal_table == Some(InternalTableRole::Wrapper) {
            return false;
        }
        css_box
            .children()
            .iter()
            .copied()
            .all(|child| visit(boxes, child, root))
    }

    boxes[root].display.internal_table == Some(InternalTableRole::Wrapper)
        && visit(boxes, root, root)
}

pub(in crate::layout) fn retained_ancestor_styles_unchanged<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    previous_styles: &StylePlane<Id>,
    root: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut current = boxes[root].parent();
    while let Some(box_id) = current {
        if let Some(node) = boxes.origin_node(box_id)
            && styles.get(node) != previous_styles.get(node)
        {
            return false;
        }
        current = boxes[box_id].parent();
    }
    true
}

pub(in crate::layout) fn inherited_font_size<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    box_id: BoxId,
) -> f32
where
    Id: Copy + Eq + Hash,
{
    let mut ancestors = Vec::new();
    let mut current = boxes[box_id].parent();
    while let Some(parent) = current {
        ancestors.push(parent);
        current = boxes[parent].parent();
    }
    ancestors.reverse();
    ancestors.into_iter().fold(16.0, |font_size, ancestor| {
        boxes
            .origin_node(ancestor)
            .and_then(|node| styles.get(node))
            .map_or(font_size, |style| font_size_px(&style.font_size, font_size))
    })
}

pub(in crate::layout) fn same_retained_root_size(left: PhysicalRect, right: PhysicalRect) -> bool {
    (left.width - right.width).abs() <= 0.01 && (left.height - right.height).abs() <= 0.01
}
