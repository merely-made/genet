use super::*;

const HTML: u8 = 1;
const BODY: u8 = 2;
const STRIP: u8 = 3;

fn element(
    node: u8,
    display: DisplayRole,
    positioning: PositioningScheme,
    children: Vec<BoxTreeInput<u8>>,
) -> BoxTreeInput<u8> {
    BoxTreeInput::new(
        BoxOrigin::Element(node),
        display,
        FlowAxes::HORIZONTAL_LTR,
        positioning,
        false,
        children,
    )
}

fn row(index: u8) -> BoxTreeInput<u8> {
    let text = BoxTreeInput::text(
        BoxOrigin::Text(100 + index),
        FlowAxes::HORIZONTAL_LTR,
        false,
        false,
    );
    let cell = element(
        50 + index,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Absolute,
        vec![text],
    );
    element(
        10 + index,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Absolute,
        vec![cell],
    )
}

fn document(
    rows: &[u8],
    body: DisplayRole,
    extra: Vec<BoxTreeInput<u8>>,
    strip_extra: Vec<BoxTreeInput<u8>>,
) -> CssBoxTree<u8> {
    let mut strip_children = rows.iter().copied().map(row).collect::<Vec<_>>();
    strip_children.extend(strip_extra);
    let strip = element(
        STRIP,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Absolute,
        strip_children,
    );
    let mut body_children = vec![strip];
    body_children.extend(extra);
    generate_box_tree([element(
        HTML,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Static,
        vec![element(
            BODY,
            body,
            PositioningScheme::Relative,
            body_children,
        )],
    )])
}

fn in_top_layer(kept: u8, last: &[u8]) -> CssBoxTree<u8> {
    let marks = last.iter().map(|&node| {
        element(
            node,
            DisplayRole::BLOCK_FLOW,
            PositioningScheme::Absolute,
            Vec::new(),
        )
    });
    let inner = element(
        kept,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Static,
        marks.collect(),
    );
    let layer = element(
        21,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Fixed,
        vec![inner],
    )
    .with_containing_block_establishment(ContainingBlockEstablishment::NONE)
    .with_top_layer(true);
    let around = element(
        20,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Relative,
        vec![layer],
    )
    .with_containing_block_establishment(ContainingBlockEstablishment::fixed_and_absolute());
    generate_box_tree([element(
        HTML,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Static,
        vec![around],
    )])
}

#[test]
fn a_box_in_the_top_layer_knows_nothing_of_the_boxes_around_it() {
    let tree = in_top_layer(22, &[23]);
    let of = |node| &tree[tree.principal_box(node).expect("a box")];
    assert_eq!(of(20).containing_block_establishment.fixed, true);
    assert_eq!(of(21).containing_block, ContainingBlock::Initial);
    assert_eq!(of(23).containing_block, ContainingBlock::Initial);
    assert_eq!(of(21).parent(), tree.principal_box(20));
}

#[test]
fn a_box_entering_the_top_layer_matches_regeneration() {
    let previous = in_top_layer(22, &[23]);
    let mut spliced = previous.clone();
    let inner = spliced.principal_box(22).unwrap();
    let entering = element(
        24,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Absolute,
        Vec::new(),
    );
    spliced.insert_generated_child(inner, 1, entering).unwrap();
    assert_same_tree(
        &spliced,
        &regenerated(&previous, in_top_layer(22, &[23, 24])),
    );
}

fn plain(rows: &[u8]) -> CssBoxTree<u8> {
    document(rows, DisplayRole::BLOCK_FLOW, Vec::new(), Vec::new())
}

fn assert_same_tree(spliced: &CssBoxTree<u8>, regenerated: &CssBoxTree<u8>) {
    assert_eq!(spliced.roots, regenerated.roots);
    assert_eq!(
        spliced.iter().collect::<Vec<_>>(),
        regenerated.iter().collect::<Vec<_>>(),
        "iteration order and box contents"
    );
    assert_eq!(spliced.highest_id(), regenerated.highest_id());
    assert_eq!(spliced.principal_boxes, regenerated.principal_boxes);
    assert_eq!(spliced.boxes_by_node, regenerated.boxes_by_node);
}

fn regenerated(previous: &CssBoxTree<u8>, next: CssBoxTree<u8>) -> CssBoxTree<u8> {
    let mut next = next;
    next.reconcile_identifiers(previous);
    next
}

fn strip_of(tree: &CssBoxTree<u8>) -> BoxId {
    tree.principal_box(STRIP).unwrap()
}

#[test]
fn rows_entering_at_the_bottom_and_leaving_at_the_top_match_regeneration() {
    let previous = plain(&[1, 2, 3]);
    let mut spliced = previous.clone();
    let strip = strip_of(&spliced);
    spliced.insert_generated_child(strip, 3, row(4)).unwrap();
    spliced.insert_generated_child(strip, 4, row(5)).unwrap();
    assert!(spliced.remove_subtree(spliced.principal_box(11).unwrap()));
    assert_same_tree(&spliced, &regenerated(&previous, plain(&[2, 3, 4, 5])));
}

#[test]
fn rows_entering_at_the_top_and_leaving_at_the_bottom_match_regeneration() {
    let previous = plain(&[3, 4, 5]);
    let mut spliced = previous.clone();
    let strip = strip_of(&spliced);
    spliced.insert_generated_child(strip, 0, row(1)).unwrap();
    spliced.insert_generated_child(strip, 1, row(2)).unwrap();
    assert!(spliced.remove_subtree(spliced.principal_box(15).unwrap()));
    assert_same_tree(&spliced, &regenerated(&previous, plain(&[1, 2, 3, 4])));
}

#[test]
fn a_row_entering_between_kept_rows_iterates_in_tree_order() {
    let previous = plain(&[1, 3]);
    let mut spliced = previous.clone();
    spliced
        .insert_generated_child(strip_of(&spliced), 1, row(2))
        .unwrap();
    assert_same_tree(&spliced, &regenerated(&previous, plain(&[1, 2, 3])));

    let initial = plain(&[]);
    spliced.reconcile_identifiers(&initial);
    assert_same_tree(&spliced, &regenerated(&initial, plain(&[1, 2, 3])));
}

#[test]
fn entering_into_an_empty_parent_and_leaving_it_empty_match_regeneration() {
    let previous = plain(&[]);
    let mut spliced = previous.clone();
    spliced
        .insert_generated_child(strip_of(&spliced), 0, row(1))
        .unwrap();
    let entered = regenerated(&previous, plain(&[1]));
    assert_same_tree(&spliced, &entered);
    assert!(spliced.remove_subtree(spliced.principal_box(11).unwrap()));
    assert_same_tree(&spliced, &regenerated(&entered, plain(&[])));
}

#[test]
fn fresh_ids_follow_the_highest_live_id_independent_of_storage_order() {
    let mut previous = plain(&[1, 2]);
    let strip = strip_of(&previous);
    let row_three = previous.insert_generated_child(strip, 0, row(3)).unwrap();
    let highest = previous.highest_id().unwrap();
    assert_ne!(
        previous.iter().last().map(|(id, _)| id),
        Some(highest),
        "iteration is in tree order"
    );

    let row_two = previous.principal_box(12).unwrap();
    assert!(previous.remove_subtree(row_two));
    assert!(!previous.contains_box(row_two));
    assert_eq!(previous.highest_id(), Some(highest));

    let mut spliced = previous.clone();
    let row_four = spliced.insert_generated_child(strip, 0, row(4)).unwrap();
    assert_eq!(row_four.index(), highest.index() + 1);
    assert_same_tree(&spliced, &regenerated(&previous, plain(&[4, 3, 1])));

    assert!(previous.remove_subtree(row_three));
    assert!(!previous.contains_box(highest));
    assert_eq!(previous.highest_id(), plain(&[1]).highest_id());
    let mut spliced = previous.clone();
    let reused = spliced.insert_generated_child(strip, 0, row(4)).unwrap();
    assert_eq!(reused.index(), previous.highest_id().unwrap().index() + 1);
    assert_same_tree(&spliced, &regenerated(&previous, plain(&[4, 1])));

    assert!(spliced.remove_subtree(spliced.roots()[0]));
    assert_eq!(spliced.highest_id(), None);
}

#[test]
fn repeated_multirow_shifts_keep_slots_dense_and_writes_local() {
    let mut tree = plain(&(3..15).collect::<Vec<_>>());
    let strip = strip_of(&tree);
    let live_boxes = tree.len();
    let mut warmed_capacity = None;
    let shifts = [(15..17, 3..5, 12, 5..17), (3..5, 15..17, 0, 3..15)];
    for (entering, leaving, index, expected) in shifts.into_iter().cycle().take(64) {
        let previous = tree.clone();
        let before = tree.slot_writes();
        for (offset, row_index) in entering.enumerate() {
            tree.insert_generated_child(strip, index + offset, row(row_index))
                .unwrap();
        }
        let after_insertion = tree.slot_writes();
        assert_eq!(after_insertion - before, 6, "one write per inserted box");
        for row_index in leaving {
            let root = tree.principal_box(10 + row_index).unwrap();
            assert!(tree.remove_subtree(root));
            assert!(!tree.contains_box(root));
        }
        assert!((6..=12).contains(&(tree.slot_writes() - after_insertion)));
        assert_eq!(tree.len(), live_boxes);
        assert_eq!(tree.ids.len(), live_boxes);
        let capacity = *warmed_capacity.get_or_insert((tree.boxes.capacity(), tree.ids.capacity()));
        assert_eq!((tree.boxes.capacity(), tree.ids.capacity()), capacity);
        assert_same_tree(
            &tree,
            &regenerated(&previous, plain(&expected.collect::<Vec<_>>())),
        );
    }
}

#[test]
fn full_tree_clones_count_copied_boxes_on_the_result() {
    let tree = plain(&[1, 2, 3]);
    let copied = tree.clone();
    assert_eq!(tree.copied_boxes(), 0);
    assert_eq!(copied.copied_boxes(), tree.len());
    assert_eq!(copied.clone().copied_boxes(), 2 * tree.len());
    assert_eq!(copied.slot_writes(), tree.slot_writes());
}

#[test]
fn public_push_preserves_append_order_across_parent_branches() {
    let css_box = |node| {
        CssBox::new(
            BoxOrigin::Element(node),
            DisplayRole::BLOCK_FLOW,
            FlowAxes::HORIZONTAL_LTR,
            PositioningScheme::Static,
            false,
            None,
            ContainingBlock::Initial,
        )
    };
    let mut tree = CssBoxTree::default();
    let first_root = tree.push(css_box(1), None, true);
    let second_root = tree.push(css_box(2), None, true);
    let child = tree.push(css_box(3), Some(first_root), true);
    assert!(
        tree.iter()
            .map(|(id, _)| id)
            .eq([first_root, second_root, child])
    );
    assert!(tree.remove_subtree(second_root));
    assert_eq!(tree[child].parent(), Some(first_root));
    assert!(tree.iter().map(|(id, _)| id).eq([first_root, child]));
}

#[test]
fn the_entering_row_takes_its_containing_blocks_from_its_ancestors() {
    let mut tree = plain(&[]);
    let strip = strip_of(&tree);
    let root = tree.insert_generated_child(strip, 0, row(1)).unwrap();
    assert_eq!(tree[root].containing_block, ContainingBlock::Box(strip));
    let cell = tree[root].children()[0];
    assert_eq!(tree[cell].containing_block, ContainingBlock::Box(root));
}

#[test]
fn removing_an_unknown_box_changes_nothing() {
    let mut tree = plain(&[1]);
    let before = tree.clone();
    assert!(!tree.remove_subtree(BoxId(999)));
    assert_same_tree(&tree, &before);
}

fn assert_refused(
    mut tree: CssBoxTree<u8>,
    parent: BoxId,
    index: usize,
    input: BoxTreeInput<u8>,
    reason: ChildSpliceRefusal,
) {
    let before = tree.clone();
    assert_eq!(
        tree.insert_generated_child(parent, index, input),
        Err(reason)
    );
    assert_eq!(tree.slot_writes(), before.slot_writes());
    assert_same_tree(&tree, &before);
}

#[test]
fn an_inline_parent_is_refused() {
    let tree = plain(&[1]);
    let cell = tree[tree.principal_box(11).unwrap()].children()[0];
    let text = tree[cell].children()[0];
    assert_refused(tree, text, 0, row(2), ChildSpliceRefusal::Parent);
}

#[test]
fn an_index_past_the_children_is_refused() {
    let tree = plain(&[1]);
    let strip = strip_of(&tree);
    assert_refused(tree, strip, 2, row(2), ChildSpliceRefusal::Index);
}

fn in_flow(node: u8) -> BoxTreeInput<u8> {
    element(
        node,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Static,
        Vec::new(),
    )
}

fn list(display: DisplayRole, nodes: &[u8]) -> CssBoxTree<u8> {
    let children = nodes.iter().copied().map(in_flow).collect();
    generate_box_tree([element(STRIP, display, PositioningScheme::Static, children)])
}

#[test]
fn an_in_flow_block_joins_and_leaves_a_list_of_blocks() {
    let displays = [
        DisplayInside::Flow,
        DisplayInside::Flex,
        DisplayInside::Grid,
    ];
    for inside in displays {
        let display = DisplayRole {
            inside: Some(inside),
            ..DisplayRole::BLOCK_FLOW
        };
        let previous = list(display, &[61, 63]);
        let mut spliced = previous.clone();
        let strip = strip_of(&spliced);
        spliced
            .insert_generated_child(strip, 1, in_flow(62))
            .unwrap();
        assert_same_tree(
            &spliced,
            &regenerated(&previous, list(display, &[61, 62, 63])),
        );
        let leaving = [spliced.principal_box(61).unwrap()].into_iter().collect();
        assert!(spliced.outlives_children(strip, &leaving));
        assert!(spliced.remove_subtree(spliced.principal_box(61).unwrap()));
        assert_same_tree(&spliced, &regenerated(&previous, list(display, &[62, 63])));
        let all = spliced[strip].children().iter().copied().collect();
        assert_eq!(
            spliced.outlives_children(strip, &all),
            inside != DisplayInside::Flow,
            "an empty flow parent formats inline content"
        );
    }
}

#[test]
fn an_inline_sibling_is_refused() {
    let static_child =
        BoxTreeInput::text(BoxOrigin::Text(60), FlowAxes::HORIZONTAL_LTR, false, false);
    let tree = document(
        &[1],
        DisplayRole::BLOCK_FLOW,
        Vec::new(),
        vec![static_child],
    );
    let strip = strip_of(&tree);
    assert_refused(tree, strip, 1, row(2), ChildSpliceRefusal::InlineSibling);
}

#[test]
fn the_first_in_flow_child_is_refused() {
    let tree = plain(&[1]);
    let strip = strip_of(&tree);
    let in_flow = element(
        12,
        DisplayRole::BLOCK_FLOW,
        PositioningScheme::Static,
        Vec::new(),
    );
    assert_refused(
        tree,
        strip,
        1,
        in_flow,
        ChildSpliceRefusal::FirstInFlowBlock,
    );
}

#[test]
fn a_child_generating_no_box_is_refused() {
    let tree = plain(&[1]);
    let strip = strip_of(&tree);
    let mut hidden = row(2);
    hidden.display.generation = BoxGeneration::None;
    assert_refused(tree, strip, 1, hidden, ChildSpliceRefusal::NotOneBlock);
}

#[test]
fn an_inline_ancestor_is_refused() {
    let tree = document(&[1], DisplayRole::INLINE_FLOW, Vec::new(), Vec::new());
    let strip = strip_of(&tree);
    assert_refused(tree, strip, 1, row(2), ChildSpliceRefusal::AncestorContext);
}

#[test]
fn an_ancestor_among_table_parts_is_refused() {
    let table_row = element(
        70,
        DisplayRole {
            generation: BoxGeneration::Normal,
            outside: None,
            inside: None,
            list_item: false,
            internal_table: Some(InternalTableRole::Row),
        },
        PositioningScheme::Static,
        Vec::new(),
    );
    let tree = document(&[1], DisplayRole::BLOCK_FLOW, vec![table_row], Vec::new());
    let strip = strip_of(&tree);
    assert_refused(tree, strip, 1, row(2), ChildSpliceRefusal::AncestorContext);
}

#[test]
fn a_node_that_already_has_boxes_is_refused() {
    let tree = plain(&[1]);
    let strip = strip_of(&tree);
    assert_refused(tree, strip, 1, row(1), ChildSpliceRefusal::NodeHasBoxes);
}
