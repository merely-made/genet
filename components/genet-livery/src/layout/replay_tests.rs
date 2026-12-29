use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDomMut, QualName};

use super::scroll_batch::phase;
use super::scroll_batch_tests::harness::{Observed, ahem_text_system, attr, by_id, observe};
use super::*;
use crate::{IncrementalStyle, InteractionStates, StyleSet, resolve_styles};

mod grids;
mod inline_blocks;
mod menus;
mod repaints;
mod splices;
mod tables;
mod timing;
mod window_overflow;

const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 300.0;

const CSS: &str = "html, body { margin: 0; padding: 0; font: 10px monospace; } \
    #body { width: 300px; border: 2px solid black; padding: 3px; } \
    .row { padding: 1px 4px; margin: 2px 0; border-bottom: 1px solid gray; } \
    .row > span { color: green; } .tag { position: relative; left: 3px; } \
    .row:nth-child(odd) { background-color: #eee; } \
    .badge { position: absolute; right: 2px; top: 1px; width: 20px; height: 6px; } \
    .holds { position: relative; } .tall { padding-top: 7px; } .flex { display: flex; } \
    .hot { background-color: yellow; } .big { font-size: 13px; } \
    .loose { line-height: 1.37; } .grow { flex: 1; } .gone { display: none; } .open { display: contents; } \
    .hides { overflow: hidden; } .scrolls { overflow: scroll; } \
    .boxed { container-type: inline-size; flex: 1; } \
    .half { width: 50cqw; } .indents { font-size: 20px; text-indent: 2ch; } \
    .small { font-size: 10px; } .indents-less { text-indent: 1ch; } \
    .marked::before { content: '*'; font-size: 5px; }";

struct Page {
    dom: ScriptedDom,
    sheets: StyleSet,
    styles: StylePlane<NodeId>,
    layout: LiveryLayout<NodeId>,
    text: TextSystem,
    session: IncrementalStyle<NodeId>,
    work: BorrowedLayoutWork,
    /// The copy from before the last change, after catching up with it.
    caught_up: Option<(StylePlane<NodeId>, LiveryLayout<NodeId>)>,
}

fn row_html(index: usize) -> String {
    match index % 4 {
        0 => format!("<div class=row id=r{index}>row {index} <span>one two</span></div>"),
        1 => format!(
            "<div class=\"row holds\" id=r{index}><div class=tag>row {index}</div>\
             <div class=badge id=b{index}></div></div>"
        ),
        2 => format!(
            "<div class=\"row flex\" id=r{index}><div class=grow>row {index}</div>\
             <div>end</div></div>"
        ),
        _ => format!("<div class=row id=r{index}><p>row {index}</p><p>second line</p></div>"),
    }
}

fn list_html(rows: usize) -> String {
    let rows = (0..rows).map(row_html).collect::<String>();
    format!(
        "<html><body><div id=head>title</div><div id=body><div id=rows>{rows}</div></div><div id=foot>foot</div></body></html>"
    )
}

impl Page {
    fn new(html: &str) -> Self {
        let mut dom = ScriptedDom::from_serialized_document(html);
        dom.drain_mutations(&mut Vec::new());
        let sheets = StyleSet::cambium(&[CSS]);
        let mut text = ahem_text_system();
        let (styles, layout) = fresh_layout(&dom, &sheets, &mut text);
        let mut session = IncrementalStyle::new();
        let device = Device::screen(WIDTH, HEIGHT);
        session.update(&dom, &sheets, &device, &InteractionStates::default(), &[]);
        Self {
            dom,
            sheets,
            styles,
            layout,
            text,
            session,
            work: BorrowedLayoutWork::default(),
            caught_up: None,
        }
    }

    fn change(&mut self, edit: impl FnOnce(&mut ScriptedDom)) -> bool {
        edit(&mut self.dom);
        let (styles, layout) = (self.styles.clone(), self.layout.clone());
        let mut delta = None;
        let retained = self.relayout_with(Some(&mut delta));
        self.caught_up = delta.map(|delta| {
            delta
                .apply(&self.dom, styles, layout)
                .expect("the older copy catches up")
        });
        retained
    }

    fn relayout(&mut self) -> bool {
        self.relayout_with(None)
    }

    fn relayout_with(&mut self, delta: Option<&mut Option<ScrollBatchDelta<NodeId>>>) -> bool {
        let mut mutations = Vec::new();
        self.dom.drain_mutations(&mut mutations);
        let device = Device::screen(WIDTH, HEIGHT);
        let states = InteractionStates::default();
        phase!(
            "restyle",
            self.session
                .update(&self.dom, &self.sheets, &device, &states, &mutations)
        );
        self.layout
            .relayout_borrowed_dom_profiled_with_delta(
                &self.dom,
                &self.sheets,
                self.session.styles(),
                &mut self.styles,
                self.session.restyled_elements(),
                ViewportSizes::uniform(WIDTH, HEIGHT),
                &mutations,
                &mut self.text,
                &HashMap::<String, Vec<u8>>::new(),
                &mut self.work,
                delta,
            )
            .expect("retained relayout")
    }

    /// The change was laid out alone, in at most `boxes` boxes, and equals a full layout.
    #[track_caller]
    fn holds(&mut self, boxes: usize, edit: impl FnOnce(&mut ScriptedDom)) {
        assert!(self.change(edit), "refused: {:?}", self.work.route);
        let alone = [BorrowedLayoutRoute::Changed, BorrowedLayoutRoute::TextRoot];
        assert!(alone.contains(&self.work.route), "{:?}", self.work.route);
        assert!(
            self.work.formatted_fragments <= boxes,
            "laid out {} boxes, expected at most {boxes}",
            self.work.formatted_fragments
        );
        self.equals_a_full_layout();
    }

    fn equals_a_full_layout(&mut self) {
        let retained = self.observed();
        let (styles, layout) = fresh_layout(&self.dom, &self.sheets, &mut self.text);
        assert!(
            styles == self.styles,
            "the adopted styles are the resolved ones"
        );
        let needles = needles();
        let fresh = observe(&self.dom, &styles, &layout, &mut self.text, &needles);
        retained.assert_eq(&fresh);
        if let Some(older) = self.caught_up.take() {
            (self.styles, self.layout) = older;
            assert!(styles == self.styles, "the older styles caught up");
            self.observed().assert_eq(&fresh);
        }
    }

    fn observed(&mut self) -> Observed {
        observe(
            &self.dom,
            &self.styles,
            &self.layout,
            &mut self.text,
            &needles(),
        )
    }
}

fn needles() -> Vec<String> {
    [
        "title", "row 0", "row 7", "row 42", "row 98", "end", "second", "foot", "fresh",
    ]
    .map(str::to_string)
    .to_vec()
}

fn fresh_layout(
    dom: &ScriptedDom,
    sheets: &StyleSet,
    text: &mut TextSystem,
) -> (StylePlane<NodeId>, LiveryLayout<NodeId>) {
    let device = Device::screen(WIDTH, HEIGHT);
    let cascade = resolve_styles(dom, sheets, &device, &InteractionStates::default());
    layout_with_text_system(
        dom,
        &cascade,
        WIDTH,
        HEIGHT,
        ViewportSizes::uniform(WIDTH, HEIGHT),
        text,
        &HashMap::<String, Vec<u8>>::new(),
    )
    .expect("fresh layout")
}

fn text_in(dom: &ScriptedDom, id: &str) -> NodeId {
    let mut pending = vec![by_id(dom, id)];
    while let Some(node) = pending.pop() {
        if dom.kind(node) == NodeKind::Text {
            return node;
        }
        let children = dom.dom_children(node).collect::<Vec<_>>();
        pending.extend(children.into_iter().rev());
    }
    panic!("no text in {id}")
}

#[test]
fn the_viewport_follows_the_overflow_of_html_and_body() {
    use livery::values::Overflow::{Hidden, Scroll};

    let html = list_html(8).replace("<html><body>", "<html id=root><body id=sheet>");
    let mut page = Page::new(&html);
    for (id, class, expected) in [
        ("sheet", "hides", Some([Hidden; 2])),
        ("r3", "row hot", Some([Hidden; 2])),
        ("root", "scrolls", Some([Scroll; 2])),
        ("root", "hides", Some([Hidden; 2])),
        ("sheet", "scrolls", Some([Hidden; 2])),
        ("root", "", Some([Scroll; 2])),
        ("sheet", "", None),
    ] {
        let laid_out = page.change(|dom| {
            let node = by_id(dom, id);
            dom.set_attribute(node, attr("class"), class);
        });
        assert!(laid_out, "{id}.{class}: {:?}", page.work.route);
        assert_eq!(page.styles.viewport_overflow(), expected, "{id}.{class}");
        page.equals_a_full_layout();
    }
}

fn set_text(dom: &mut ScriptedDom, id: &str, value: &str) {
    let node = text_in(dom, id);
    dom.set_text(node, value);
}

fn add_row(dom: &mut ScriptedDom, id: &str, before: Option<&str>) {
    let name = QualName::new(None, Namespace::from(""), LocalName::from("div"));
    let row = dom.create_element(name);
    dom.set_attribute(row, attr("class"), "row");
    dom.set_attribute(row, attr("id"), id);
    let text = dom.create_text("fresh row");
    dom.append_child(row, text);
    let before = before.map(|id| by_id(dom, id));
    let rows = by_id(dom, "rows");
    dom.insert_before(rows, row, before);
}

const SIZES: [usize; 2] = [100, 1_000];

#[test]
fn a_text_change_of_the_same_size_lays_out_one_row() {
    for rows in SIZES {
        let mut page = Page::new(&list_html(rows));
        for row in [0, 1, 42, 43, 98] {
            let id = format!("r{row}");
            page.holds(20, |dom| set_text(dom, &id, "abcde "));
        }
    }
}

#[test]
fn a_text_change_that_wraps_moves_what_follows() {
    let long = "a long line that has to wrap more than once in this narrow list ".repeat(2);
    for rows in SIZES {
        let mut page = Page::new(&list_html(rows));
        page.holds(20, |dom| set_text(dom, "r42", &long));
        page.holds(20, |dom| set_text(dom, "r3", &long));
        page.holds(20, |dom| set_text(dom, "r42", "short"));
    }
}

#[test]
fn a_class_change_lays_out_one_row() {
    for rows in SIZES {
        let mut page = Page::new(&list_html(rows));
        page.holds(20, |dom| {
            dom.set_attribute(by_id(dom, "r40"), attr("class"), "row tall")
        });
        page.holds(20, |dom| {
            dom.set_attribute(by_id(dom, "r40"), attr("class"), "row hot")
        });
        page.holds(20, |dom| {
            dom.set_attribute(by_id(dom, "r43"), attr("class"), "row big")
        });
        page.holds(20, |dom| {
            dom.set_attribute(by_id(dom, "r44"), attr("class"), "row gone")
        });
        page.holds(20, |dom| {
            dom.set_attribute(by_id(dom, "r44"), attr("class"), "row")
        });
        page.holds(20, |dom| {
            dom.set_attribute(by_id(dom, "r46"), attr("class"), "row")
        });
    }
}

#[test]
fn inserting_removing_and_moving_rows_reuses_the_others() {
    for rows in SIZES {
        let mut page = Page::new(&list_html(rows));
        page.holds(20, |dom| add_row(dom, "n1", None));
        page.holds(20, |dom| add_row(dom, "n2", Some("r42")));
        page.holds(20, |dom| {
            let row = by_id(dom, "r43");
            dom.remove(row);
        });
        page.holds(20, |dom| {
            let (row, rows, before) = (by_id(dom, "r7"), by_id(dom, "rows"), by_id(dom, "r60"));
            dom.insert_before(rows, row, Some(before));
        });
    }
}

#[test]
fn two_rows_in_one_frame() {
    for rows in SIZES {
        let mut page = Page::new(&list_html(rows));
        page.holds(30, |dom| {
            set_text(dom, "r5", "changed");
            set_text(dom, "r90", "changed as well");
        });
        page.holds(30, |dom| {
            set_text(dom, "r6", "again");
            add_row(dom, "n1", Some("r50"));
        });
    }
}

#[test]
fn a_row_without_a_box_of_its_own_restyles_its_text() {
    let mut page = Page::new(&list_html(100));
    page.holds(20, |dom| {
        dom.set_attribute(by_id(dom, "r44"), attr("class"), "row open")
    });
    page.holds(20, |dom| {
        dom.set_attribute(by_id(dom, "r44"), attr("class"), "row open big")
    });
    page.holds(20, |dom| {
        dom.set_attribute(by_id(dom, "r44"), attr("class"), "row")
    });
}

#[test]
fn a_control_with_content_is_reused_as_a_container() {
    let mut page = Page::new(
        "<html><body><div id=body><div id=rows><button id=b>Press <span>this</span></button>\
         <div id=r class=row>row</div><textarea>typed</textarea><select><option>one</select>\
         <div>last</div></div></div></body></html>",
    );
    assert!(page.change(|dom| set_text(dom, "r", "a row long enough to wrap onto a second line")));
    page.equals_a_full_layout();
    let row = by_id(&page.dom, "r");
    assert!(page.change(|dom| dom.set_attribute(row, attr("class"), "row tall")));
    page.equals_a_full_layout();
}

#[test]
fn a_change_of_paint_alone_lays_out_nothing() {
    let mut page = Page::new(&list_html(100));
    for (class, restyled) in [("row hot", 1), ("row hot other", 0), ("row", 1)] {
        assert!(page.change(|dom| dom.set_attribute(by_id(dom, "r43"), attr("class"), class)));
        assert_eq!(page.work.formatted_fragments, 0, "{class}");
        assert_eq!(page.work.restyled_nodes, restyled, "{class}");
        page.equals_a_full_layout();
    }
}

#[test]
fn a_text_change_stops_at_the_row_that_keeps_its_size() {
    let mut page = Page::new(&list_html(1_000));
    for row in [1, 2, 3, 600] {
        let id = format!("r{row}");
        page.holds(8, |dom| set_text(dom, &id, "xyz"));
        page.holds(8, |dom| set_text(dom, &id, "wide enough"));
    }
}

#[test]
fn moving_a_fractional_width_text_run_keeps_its_paint_bounds() {
    let mut page = Page::new(
        "<html><body><div id=body><div id=rows><span id=label>long label here</span>\
         <span style='display:inline-block;width:21.1px'>Go</span></div></div></body></html>",
    );
    for label in ["x", "long label here", "x"] {
        assert!(page.change(|dom| set_text(dom, "label", label)));
        page.equals_a_full_layout();
    }
}

#[test]
fn rows_of_a_fractional_height_match_a_full_layout() {
    let mut page = Page::new(&list_html(100));
    assert!(
        page.change(|dom| {
            let list = by_id(dom, "rows");
            dom.set_attribute(list, attr("class"), "loose");
        }) || page.work.route != BorrowedLayoutRoute::Changed
    );
    let mut page = Page::new(&list_html(100).replace("id=rows", "id=rows class=loose"));
    let retained = page.change(|dom| add_row(dom, "n1", Some("r42")));
    if retained {
        page.equals_a_full_layout();
    }
    let mut page = Page::new(&list_html(100).replace("id=rows", "id=rows class=loose"));
    page.holds(20, |dom| set_text(dom, "r42", "abcde "));
}

fn boxed_html() -> String {
    list_html(8).replace(
        "<div id=head>title</div>",
        "<div id=head>title</div><div class=flex><div id=box class=boxed>\
         <div id=half class=half>half</div><p id=plain>plain</p></div>\
         <p id=beside>0123456789</p></div>",
    )
}

fn set_class(dom: &mut ScriptedDom, id: &str, class: &str) {
    let node = by_id(dom, id);
    dom.set_attribute(node, attr("class"), class);
}

#[test]
fn a_container_that_changes_size_asks_for_a_full_layout() {
    let mut page = Page::new(&boxed_html());
    let width = |page: &Page| page.layout.get(by_id(&page.dom, "half")).unwrap().width;
    assert_eq!(width(&page), (WIDTH - 100.0) / 2.0);
    page.holds(30, |dom| {
        set_text(dom, "plain", "a taller text ".repeat(9).as_str())
    });
    page.holds(20, |dom| set_text(dom, "r3", "changed"));

    assert!(!page.change(|dom| set_text(dom, "beside", "01234567890123456789")));
    assert_eq!(page.work.route, BorrowedLayoutRoute::ContainerQueries);
    (page.styles, page.layout) = fresh_layout(&page.dom, &page.sheets, &mut page.text);
    assert_eq!(width(&page), (WIDTH - 200.0) / 2.0);
    page.holds(30, |dom| set_text(dom, "half", "still half"));
}

#[test]
fn a_length_that_waits_for_a_font_follows_the_box_that_declares_it() {
    let html = list_html(8).replace(
        "<div id=head>title</div>",
        "<div id=head>title</div><div id=outer class=indents>\
         <div id=middle class=small><p id=inner class=marked>inner text</p></div></div>",
    );
    let mut page = Page::new(&html);
    let indent = |page: &Page| {
        ["outer", "middle", "inner"].map(|id| {
            page.styles
                .computed_style(by_id(&page.dom, id), "text-indent")
                .unwrap()
        })
    };
    assert_eq!(indent(&page), ["40px"; 3]);
    page.holds(20, |dom| set_class(dom, "inner", "big"));
    assert_eq!(indent(&page), ["40px"; 3]);
    page.holds(20, |dom| set_class(dom, "middle", "small indents-less"));
    assert_eq!(indent(&page), ["40px", "10px", "10px"]);
    page.holds(20, |dom| set_class(dom, "middle", ""));
    assert_eq!(indent(&page), ["40px"; 3]);
}
