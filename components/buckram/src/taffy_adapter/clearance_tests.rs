use super::sample::*;
use super::*;
use FloatSide::{Left, Right};

struct Part {
    style: BlockStyle,
    children: Vec<Self>,
}

impl Part {
    fn margins(mut self, top: f32, bottom: f32) -> Self {
        self.style.margin.top = FlowLengthAuto::Value(FlowLength::px(top));
        self.style.margin.bottom = FlowLengthAuto::Value(FlowLength::px(bottom));
        self
    }

    fn clear(mut self, side: FloatSide) -> Self {
        self.style.clear = match side {
            Right => ClearSide::Right,
            _ => ClearSide::Left,
        };
        self
    }

    fn padded(mut self, top: f32) -> Self {
        self.style.padding.top = FlowLength::px(top);
        self
    }

    fn flow_root(mut self) -> Self {
        self.style.establishes_bfc = true;
        self
    }

    fn build(&self, tree: &mut Tree) -> AlgorithmNodeId {
        let children: Vec<_> = self
            .children
            .iter()
            .map(|child| child.build(tree))
            .collect();
        add(tree, AlgorithmKind::Block, self.style, &children)
    }
}

fn part(height: f32) -> Part {
    Part {
        style: sized(AUTO, px(height)),
        children: Vec::new(),
    }
}

fn empty() -> Part {
    around([])
}

fn around<const N: usize>(children: [Part; N]) -> Part {
    Part {
        style: sized(AUTO, AUTO),
        children: children.into(),
    }
}

fn float(side: FloatSide) -> Part {
    let height = if side == Left { 100.0 } else { 200.0 };
    Part {
        style: BlockStyle {
            float: side,
            establishes_bfc: true,
            ..sized(px(10.0), px(height))
        },
        children: Vec::new(),
    }
}

fn tops<const N: usize>(parts: [Part; N]) -> Vec<f32> {
    fn collect(tree: &Tree, id: AlgorithmNodeId, origin: f32, tops: &mut Vec<f32>) {
        for &child in tree.children(id) {
            let top = origin + tree.layout(child).y;
            tops.push(top);
            collect(tree, child, top, tops);
        }
    }
    let mut tree = Tree::new();
    let mut page = around(parts);
    page.style.size.width = px(300.0);
    let root = page.build(&mut tree);
    lay_out(&mut tree, root);
    let mut tops = Vec::new();
    collect(&tree, root, 0.0, &mut tops);
    tops
}

#[test]
fn margins_that_reach_the_end_of_the_float_need_no_clearance() {
    let cleared = |margin| part(10.0).clear(Left).margins(margin, 0.0);
    assert_eq!(
        tops([float(Left), around([around([cleared(150.0)])]).padded(1.0)]),
        [0.0, 0.0, 151.0, 151.0]
    );
    assert_eq!(
        tops([part(5.0), float(Left), around([around([cleared(100.0)])])]),
        [0.0, 5.0, 105.0, 105.0, 105.0]
    );
    let middle = around([cleared(10.0)]).margins(120.0, 0.0);
    assert_eq!(
        tops([part(5.0), float(Left), around([middle]), part(10.0)]),
        [0.0, 5.0, 125.0, 125.0, 125.0, 135.0]
    );
    let root = cleared(130.0).flow_root();
    assert_eq!(
        tops([part(5.0), float(Left), around([root]), part(10.0)]),
        [0.0, 5.0, 135.0, 135.0, 145.0]
    );
}

#[test]
fn clearance_puts_a_box_right_below_the_float() {
    let cleared = |margin| part(10.0).clear(Left).margins(margin, 0.0);
    assert_eq!(
        tops([float(Left), around([around([cleared(50.0)])]).padded(1.0)]),
        [0.0, 0.0, 1.0, 100.0]
    );
    assert_eq!(
        tops([part(5.0), float(Left), cleared(99.0), part(10.0)]),
        [0.0, 5.0, 105.0, 115.0]
    );
}

#[test]
fn a_float_at_an_open_start_moves_with_the_margin_that_should_pass_it() {
    let cleared = || part(10.0).clear(Left).margins(150.0, 0.0);
    assert_eq!(
        tops([part(5.0), around([float(Left), cleared()])]),
        [0.0, 5.0, 5.0, 105.0]
    );
    assert_eq!(
        tops([part(5.0), around([float(Left), cleared()]).padded(3.0)]),
        [0.0, 5.0, 8.0, 158.0]
    );
    let nested = || {
        let cleared = around([empty().clear(Left).margins(150.0, 0.0)]);
        [float(Left), around([around([float(Right)]), cleared])]
    };
    assert_eq!(
        tops([around(nested())]),
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 100.0]
    );
    assert_eq!(tops(nested()), [0.0, 150.0, 150.0, 150.0, 150.0, 150.0]);
}

#[test]
fn a_cleared_parent_is_judged_by_its_own_margins() {
    let inner = around([part(10.0).margins(185.0, 0.0)]).clear(Right);
    assert_eq!(
        tops([
            part(5.0),
            float(Left),
            float(Right),
            around([inner]).clear(Left)
        ]),
        [0.0, 5.0, 5.0, 105.0, 205.0, 205.0]
    );
    let inner = part(10.0).clear(Right).margins(230.0, 0.0);
    assert_eq!(
        tops([
            part(5.0),
            float(Left),
            float(Right),
            around([inner]).clear(Left)
        ]),
        [0.0, 5.0, 5.0, 235.0, 235.0]
    );
}

#[test]
fn an_empty_box_with_clearance_keeps_its_margins_for_what_follows() {
    let cleared = || empty().clear(Left).margins(30.0, 20.0);
    let next = part(10.0).margins(40.0, 0.0);
    assert_eq!(
        tops([part(5.0), float(Left), around([cleared(), next])]),
        [0.0, 5.0, 5.0, 105.0, 115.0]
    );
    let parent = around([float(Left), cleared()]).margins(0.0, 40.0);
    assert_eq!(
        tops([part(5.0), parent, part(10.0)]),
        [0.0, 5.0, 5.0, 105.0, 145.0]
    );
    let second = empty().clear(Right).margins(10.0, 10.0);
    let parent = around([float(Left), float(Right), cleared(), second]);
    assert_eq!(
        tops([part(5.0), parent, part(10.0)]),
        [0.0, 5.0, 5.0, 5.0, 105.0, 205.0, 205.0]
    );
}
