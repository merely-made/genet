use crate::prelude::*;

fn sized(width: f32, height: f32) -> Style {
    Style { size: Size { width: length(width), height: length(height) }, ..Style::default() }
}

#[test]
fn reordered_items_keep_their_positioned_descendants() {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let positioned = Style { position: Position::Absolute, ..sized(5.0, 6.0) };
    let [first, second] = [positioned.clone(), positioned].map(|style| tree.new_leaf(style).unwrap());
    let item = Style { position: Position::Static, display: Display::Flex, ..sized(40.0, 20.0) };
    let a = tree.new_with_children(Style { order: 1, ..item.clone() }, &[first]).unwrap();
    let b = tree.new_with_children(item, &[second]).unwrap();
    let root = Style { display: Display::Flex, position: Position::Relative, ..sized(100.0, 100.0) };
    let root = tree.new_with_children(root, &[a, b]).unwrap();
    tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
    assert_eq!([a, b].map(|node| tree.layout(node).unwrap().location.x), [40.0, 0.0]);
    for node in [first, second] {
        assert_eq!(tree.layout(node).unwrap().size, Size { width: 5.0, height: 6.0 });
    }
}

#[test]
fn definite_height_caps_the_automatic_minimum_of_a_column_item() {
    for (content, height) in [(300.0, 200.0), (50.0, 50.0)] {
        let mut tree: TaffyTree<()> = TaffyTree::new();
        let content = tree.new_leaf(Style { flex_shrink: 0.0, ..sized(10.0, content) }).unwrap();
        let item = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_basis: length(0.0),
            ..sized(40.0, 200.0)
        };
        let item = tree.new_with_children(item, &[content]).unwrap();
        let root = Style { display: Display::Flex, flex_direction: FlexDirection::Column, ..Style::default() };
        let root = tree.new_with_children(root, &[item]).unwrap();
        tree.compute_layout(root, Size::MAX_CONTENT).unwrap();
        assert_eq!([root, item].map(|node| tree.layout(node).unwrap().size.height), [height; 2]);
    }
}
