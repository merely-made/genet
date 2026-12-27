use genet_static_dom::StaticDocument;

use super::*;
use crate::box_tree::GeneratedBoxTree;
use crate::{Device, InteractionStates, StyleSet, resolve_styles};

type Node = <StaticDocument as LayoutDom>::NodeId;

pub(crate) struct CountingDom<'a> {
    pub(crate) inner: &'a StaticDocument,
    pub(crate) reads: std::cell::Cell<usize>,
}

impl CountingDom<'_> {
    fn hit(&self) -> &StaticDocument {
        self.reads.set(self.reads.get() + 1);
        self.inner
    }
}

impl LayoutDom for CountingDom<'_> {
    type NodeId = Node;

    fn document(&self) -> Node {
        self.hit().document()
    }

    fn parent(&self, id: Node) -> Option<Node> {
        self.hit().parent(id)
    }

    fn prev_sibling(&self, id: Node) -> Option<Node> {
        self.hit().prev_sibling(id)
    }

    fn next_sibling(&self, id: Node) -> Option<Node> {
        self.hit().next_sibling(id)
    }

    fn dom_children(&self, id: Node) -> impl Iterator<Item = Node> + '_ {
        self.hit().dom_children(id)
    }

    fn kind(&self, id: Node) -> NodeKind {
        self.hit().kind(id)
    }

    fn element_name(&self, id: Node) -> Option<&layout_dom_api::QualName> {
        self.hit().element_name(id)
    }

    fn attribute(&self, id: Node, ns: &Namespace, local: &LocalName) -> Option<&str> {
        self.hit().attribute(id, ns, local)
    }

    fn attributes(&self, id: Node) -> impl Iterator<Item = layout_dom_api::AttributeView<'_>> + '_ {
        self.hit().attributes(id)
    }

    fn text(&self, id: Node) -> Option<&str> {
        self.hit().text(id)
    }
}

struct Page {
    dom: StaticDocument,
    styles: StylePlane<Node>,
    boxes: GeneratedBoxTree<Node>,
}

impl Page {
    fn new(css: &str, html: &str) -> Self {
        let dom = StaticDocument::parse(html);
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[css]),
            &Device::screen(320.0, 240.0),
            &InteractionStates::default(),
        );
        let boxes = GeneratedBoxTree::from_dom(&dom, &styles);
        Self { dom, styles, boxes }
    }

    fn block(&self) -> (&[BoxId], &ComputedValues) {
        let block = self.box_of("a");
        let node = self.boxes[block].origin.node().expect("an element");
        let style = self.styles.get(node).expect("a style");
        (self.boxes[block].children(), style)
    }

    fn box_of(&self, id: &str) -> BoxId {
        let is_wanted = |node: Node| {
            let value = self
                .dom
                .attribute(node, &Namespace::from(""), &LocalName::from("id"));
            value == Some(id)
        };
        self.boxes
            .iter()
            .find(|(_, css_box)| {
                matches!(css_box.origin, BoxOrigin::Element(node) if is_wanted(node))
            })
            .map(|(id, _)| id)
            .expect("a box of this element")
    }

    fn collected(&self) -> Collected {
        let (roots, style) = self.block();
        Collected::of(&self.dom, &self.styles, &self.boxes, roots, style)
    }

    fn group(&self) -> PreparedInlineGroup {
        let (roots, style) = self.block();
        PreparedInlineGroup::collect(&self.dom, &self.styles, &self.boxes, roots, style)
    }

    fn format(
        &self,
        text: &mut TextSystem,
        group: &PreparedInlineGroup,
        width: f32,
        intrinsic_kind: Option<IntrinsicSizeKind>,
    ) -> InlineLayout<BoxId> {
        let (roots, parent_style) = self.block();
        let request = InlineRequest {
            roots,
            parent_style,
            width,
            intrinsic_kind,
            line_constraints: None,
        };
        let quirks = LayoutDom::quirks_mode(&self.dom);
        text.format_prepared_inline_group::<Node, _>(group, &Boxes::default(), quirks, request)
            .expect("a line")
    }
}

#[derive(Default)]
struct Boxes(Option<AtomicBox>);

impl<Id> FragmentLookup<Id> for Boxes {
    fn rect(&self, _: Id) -> Option<&Fragment> {
        None
    }

    fn atomic_box(&self, _: usize, _: BoxId) -> Option<AtomicBox> {
        self.0
    }
}

const WIDTHS: [(f32, Option<IntrinsicSizeKind>); 4] = [
    (0.01, Some(IntrinsicSizeKind::MinContent)),
    (f32::INFINITY, Some(IntrinsicSizeKind::MaxContent)),
    (60.0, None),
    (250.0, None),
];

#[test]
fn a_paragraph_is_shaped_once_for_all_its_widths() {
    let page = Page::new(
        "div { overflow-wrap: anywhere; tab-size: 3 } b { padding: 0 10%; color: red }",
        "<div id=a>one two <b>three</b> four</div>",
    );
    let group = Arc::new(page.group());
    let mut ahead = TextSystem::new();
    ahead.shape_groups(&[Arc::clone(&group)]);
    assert_eq!(ahead.shaping_stats().cache_misses, 1);
    let mut late = TextSystem::new();
    let separate = page.group();
    let mut heights = Vec::new();
    for (width, intrinsic) in WIDTHS {
        let line = page.format(&mut ahead, &group, width, intrinsic);
        let other = page.format(&mut late, &separate, width, intrinsic);
        assert_eq!(line.size(), other.size());
        assert_eq!(line.baselines(), other.baselines());
        heights.push(line.height());
    }
    assert!(
        heights[0] > heights[2] && heights[2] > heights[3],
        "{heights:?}"
    );
    assert_eq!(ahead.shaping_stats().cache_misses, 1);
    assert_eq!(late.shaping_stats().cache_misses, 1);
}

#[test]
fn text_is_cut_where_an_element_keeps_its_letters_apart() {
    for (css, cuts) in [
        ("", &[][..]),
        ("color: red; padding-top: 5px", &[]),
        ("padding-left: 1px", &[1]),
        ("margin-left: 5%", &[1]),
        ("margin-left: -1px", &[1]),
        ("border-right: 1px solid", &[2]),
        ("direction: rtl; padding-left: 1px", &[2]),
        ("vertical-align: super", &[1, 2]),
        ("display: inline-block", &[1]),
    ] {
        let page = Page::new(&format!("b {{ {css} }}"), "<div id=a>x<b>y</b>z</div>");
        assert_eq!(page.collected().cuts().collect::<Vec<_>>(), cuts, "{css}");
    }
    let empty = Page::new("", "<div id=a style='position:relative'>x<b></b>z</div>");
    assert_eq!(empty.collected().cuts().count(), 0);
}

#[test]
fn edges_empty_elements_boxes_and_anchors_take_their_places_in_the_line() {
    let page = Page::new(
        "#inner { padding-left: 10% } #abs { position: absolute }",
        "<div id=a>é<b><i id=inner></i></b>ok<u id=empty></u><img id=image><s id=abs></s></div>",
    );
    let name = |id| {
        ["inner", "empty", "image", "abs"]
            .into_iter()
            .find(|name| page.box_of(name) == id)
    };
    let atomic = AtomicBox {
        width: 13.0,
        height: 8.0,
        contribution: IntrinsicSizes::new(7.0, 19.0),
        baseline: Some(3.0),
    };
    let group = page.group();
    let atoms = |boxes: &Boxes, width, intrinsic| {
        group
            .materialize::<Node, _>(boxes, width, intrinsic)
            .iter()
            .map(|atom| {
                let kind = match atom.kind {
                    AtomKind::Atomic(_) => "box",
                    AtomKind::Edge { .. } => "edge",
                    AtomKind::Empty => "empty",
                    AtomKind::Anchor => "anchor",
                    AtomKind::Space => "space",
                };
                let name = name(atom.source).expect("one of the named elements");
                format!("{name} {kind} {} {}", atom.index, atom.line_width)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(&**group.text(), "éok");
    let boxes = Boxes(Some(atomic));
    let after = |image: &str| {
        let image = format!("image box 4 {image}");
        [
            "empty empty 4 0".to_owned(),
            image,
            "abs anchor 4 0".to_owned(),
        ]
    };
    for (width, intrinsic, edge, image) in [
        (100.0, None, "inner edge 2 10", "13"),
        (200.0, None, "inner edge 2 20", "13"),
        (0.0, None, "inner empty 2 0", "13"),
        (
            0.0,
            Some(IntrinsicSizeKind::MinContent),
            "inner empty 2 0",
            "7",
        ),
        (
            0.0,
            Some(IntrinsicSizeKind::MaxContent),
            "inner empty 2 0",
            "19",
        ),
    ] {
        let found = atoms(&boxes, width, intrinsic);
        assert_eq!(found.last_chunk(), Some(&after(image)), "{found:?}");
        assert!(
            found[..found.len() - 3].iter().any(|atom| atom == edge),
            "{found:?}"
        );
    }
    assert!(group.missing_atom::<Node, _>(&boxes).is_none());
    let nothing = Boxes(None);
    assert_eq!(
        group.missing_atom::<Node, _>(&nothing),
        Some(page.box_of("image"))
    );
    assert!(
        atoms(&nothing, 100.0, None)
            .iter()
            .all(|atom| !atom.contains("box"))
    );
}

#[test]
fn the_first_letter_keeps_the_offsets_of_its_text() {
    let page = Page::new(
        "div::first-letter { color: var(--accent); font-size: 2em; line-height: 2 }",
        "<div id=a><span style='font-size:20px; --accent:green'>「T」est</span></div>",
    );
    let group = page.group();
    let [letter, tail] = &group.spans[..] else {
        panic!("a first letter and its rest");
    };
    assert!(letter.first_letter && !tail.first_letter);
    assert_eq!(&group.text()[letter.range.clone()], "「T」");
    assert_eq!(&group.text()[tail.range.clone()], "est");
    assert_eq!(crate::paint::used_font_size(&letter.style), 40.0);
    assert_eq!(crate::paint::used_font_size(&tail.style), 20.0);
    let green = ColorF::new(0.0, 128.0 / 255.0, 0.0, 1.0);
    assert_eq!(text_color(&letter.style), green);

    let line = page.format(&mut TextSystem::new(), &group, 320.0, None);
    assert_eq!(line.text_sources.len(), 1);
    assert_eq!(line.text_sources[0].range, 0.."「T」est".len());
    let clusters = line
        .items
        .iter()
        .filter_map(|item| match item {
            ShapedItem::Text(run) => Some(&run.clusters),
            ShapedItem::Box(_) => None,
        })
        .flatten()
        .map(|cluster| cluster.range.clone())
        .collect::<Vec<_>>();
    assert!(clusters.contains(&("「T」".len().."「T」e".len())));
    assert!(clusters.contains(&("「T」es".len().."「T」est".len())));
}
