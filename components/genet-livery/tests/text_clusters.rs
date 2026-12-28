use genet_livery::{
    Device, InteractionStates, LiveryLayout, StyleSet, TextCluster, TextRange, TextSystem,
    ViewportSizes, layout_with_text_system, resolve_styles,
};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::LayoutDom;
use std::collections::HashMap;

const LATO: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Lato-Medium-Liga.ttf");

struct Laid {
    dom: ScriptedDom,
    layout: LiveryLayout<NodeId>,
}

impl Laid {
    fn new(content: &str, css: &str) -> Self {
        let html = format!("<html><body>{content}</body></html>");
        let dom = ScriptedDom::from_serialized_document(&html);
        let css = format!("html, body, p {{ margin: 0; font-size: 20px }} {css}");
        let sheet = StyleSet::cambium(&[&css]);
        let (width, height) = (400.0, 300.0);
        let device = Device::screen(width, height);
        let styles = resolve_styles(&dom, &sheet, &device, &InteractionStates::default());
        let mut text = TextSystem::new();
        text.register_font_bytes(LATO.to_vec());
        let (_, layout) = layout_with_text_system(
            &dom,
            &styles,
            width,
            height,
            ViewportSizes::uniform(width, height),
            &mut text,
            &HashMap::<String, Vec<u8>>::new(),
        )
        .unwrap();
        Self { dom, layout }
    }

    fn texts(&self) -> Vec<NodeId> {
        fn walk(dom: &ScriptedDom, node: NodeId, texts: &mut Vec<NodeId>) {
            texts.extend(dom.text(node).is_some().then_some(node));
            for child in dom.dom_children(node) {
                walk(dom, child, texts);
            }
        }
        let mut texts = Vec::new();
        walk(&self.dom, self.dom.document(), &mut texts);
        texts
    }

    fn clusters(&self, node: NodeId) -> Vec<TextCluster<NodeId>> {
        let clusters = self.layout.text_clusters();
        clusters.filter(|cluster| cluster.node == node).collect()
    }
}

#[test]
fn clusters_cover_the_shown_text_and_lie_where_it_is_selected() {
    let content = "<p>one  <b>two</b> שלום e\u{301}</p>";
    let laid = Laid::new(content, "p { line-height: 50px }");
    let texts = laid.texts();
    let shown = |node| laid.layout.shown_text(node).unwrap();
    assert_eq!(
        texts.iter().map(|node| shown(*node)).collect::<Vec<_>>(),
        ["one ", "two", " שלום e\u{301}"]
    );
    for node in texts {
        let mut clusters = laid.clusters(node);
        clusters.sort_by_key(|cluster| cluster.range.start);
        let mut end = 0;
        for cluster in &clusters {
            assert_eq!(cluster.range.start, end);
            end = cluster.range.end;
            let text = &shown(node)[cluster.range.clone()];
            assert_eq!(cluster.rtl, text.starts_with(|c| c >= 'א'), "{text:?}");
            let range = TextRange {
                anchor_node: node,
                anchor_offset: cluster.range.start,
                focus_node: node,
                focus_offset: cluster.range.end,
            };
            assert_eq!(laid.layout.text_rects(range), [cluster.rect]);
            let selection = laid.layout.text_selection(range);
            if text == "\u{301}" {
                assert_eq!((cluster.rect.width, selection), (0.0, None));
                continue;
            }
            let [line] = selection.unwrap().rects[..] else {
                panic!("one rectangle");
            };
            assert_eq!([line.x, line.width], [cluster.rect.x, cluster.rect.width]);
            assert!(line.y <= cluster.rect.y && line.height >= cluster.rect.height);
        }
        assert_eq!(end, shown(node).len());
    }
}

#[test]
fn editing_boxes_follow_the_line_even_when_the_font_is_taller_or_shorter() {
    for height in [12, 50] {
        let css = format!("p {{ font-family: 'Lato Medium Liga'; line-height: {height}px }}");
        let laid = Laid::new("<p>abc אבג</p>", &css);
        let [node] = laid.texts()[..] else {
            panic!("one text node");
        };
        let mut count = 0;
        for cluster in laid.layout.selection_clusters() {
            let range = TextRange {
                anchor_node: node,
                anchor_offset: cluster.range.start,
                focus_node: node,
                focus_offset: cluster.range.end,
            };
            let selection = laid.layout.text_selection(range).unwrap();
            assert_eq!(selection.rects, [cluster.rect]);
            let caret = laid.layout.caret_rect(node, cluster.range.start).unwrap();
            assert_eq!(
                (caret.y, caret.height),
                (cluster.rect.y, cluster.rect.height)
            );
            count += 1;
        }
        assert_eq!(count, 7);
    }
}

#[test]
fn colours_inside_one_font_do_not_move_its_letters() {
    let css = "p { font-family: 'Lato Medium Liga' } i { font-style: normal; color: red }";
    let places = |content: &str| {
        let laid = Laid::new(content, css);
        let mut places = Vec::new();
        for node in laid.texts() {
            let text = laid.layout.shown_text(node).unwrap();
            let mut clusters = laid.clusters(node);
            clusters.sort_by_key(|cluster| cluster.range.start);
            places.extend(clusters.into_iter().map(|cluster| {
                let TextCluster { range, rect, .. } = cluster;
                (text[range].to_owned(), [rect.x, rect.width])
            }));
        }
        places
    };
    let plain = places("<p>an office</p>");
    assert_eq!(plain.len(), 9);
    let [f, i] = [5, 6].map(|letter| plain[letter].1[1]);
    assert_eq!(f, i, "both are half of one glyph");
    assert_eq!(places("<p>an <i>of</i><i>f</i>ice</p>"), plain);
    assert_eq!(places("<p>an off<i>i</i>ce</p>"), plain);
    for word in ["an office", "שלום עולם"] {
        let whole = places(&format!("<p>{word}</p>"));
        for (at, _) in word.char_indices().skip(1) {
            let (before, after) = word.split_at(at);
            let split = format!("<p>{before}<i>{after}</i></p>");
            assert_eq!(places(&split), whole, "{split}");
        }
    }
}

#[test]
fn places_do_not_repeat_in_text_longer_than_64_kilobytes() {
    let line = "a line of twenty six bytes";
    let lines = 3_000;
    let content = format!("<p>{}</p>", vec![line; lines].join("\n"));
    let laid = Laid::new(&content, "p { white-space: pre; line-height: 20px }");
    let [node] = laid.texts()[..] else {
        panic!("one text node");
    };
    let clusters = laid.clusters(node);
    assert!(clusters.last().unwrap().range.end > usize::from(u16::MAX));
    let first = clusters[0].rect.y;
    for cluster in clusters {
        let line = cluster.range.start / (line.len() + 1);
        assert_eq!(
            cluster.rect.y,
            first + line as f32 * 20.0,
            "byte {}",
            cluster.range.start
        );
    }
}
