use genet_livery::{Device, IncrementalStyle, InteractionStates, StyleSet, resolve_styles};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName};

const SHEETS: &[&str] = &[
    ".row:nth-child(odd) { color: red }",
    ".row:nth-child(odd) { width: 5px }",
    ".row:nth-child(3n+1) b { width: 5px }",
    ".row:nth-last-child(2) { width: 5px } .row:last-child b { color: red }",
    ".row:nth-of-type(even)::before { content: 'x'; width: 3px }",
    ".row:first-child { font-size: 30px } b { width: 2em }",
    ".row:only-child { width: 5px } .row:only-of-type b { width: 6px }",
    ".row:nth-child(2 of .on) { width: 5px }",
    ".row + .row { width: 5px } .row + .row b { height: 3px }",
    ".on ~ .row { width: 5px } .on ~ .row b { height: 3px }",
    "#rows:empty { width: 5px } #rows:empty + aside { height: 5px } #rows:empty + aside b { height: 6px }",
    ".row:not(:nth-child(2)) { width: 5px } :is(.row:nth-child(2) b) { width: 6px }",
    ".row { &:nth-child(odd) { width: 5px } &:nth-child(odd) b { width: 6px } & + & { height: 4px } }",
    "#rows:has(> .row:nth-child(4)) { width: 5px } .row:has(+ .on) { height: 5px }",
    ".row { width: calc(sibling-index() * 1px) } .row b { width: calc(sibling-count() * 1px) }",
    ".row:nth-child(even) { --gap: 7px } b { width: var(--gap, 1px) }",
    ".row:nth-child(even) { width: 7px } b { width: inherit }",
];

struct Page {
    dom: ScriptedDom,
    sheet: &'static str,
    styles: StyleSet,
    states: InteractionStates<NodeId>,
    device: Device,
    session: IncrementalStyle<NodeId>,
    made: usize,
}

fn html(local: &str) -> QualName {
    QualName::new(
        None,
        Namespace::from("http://www.w3.org/1999/xhtml"),
        LocalName::from(local),
    )
}

fn attr(local: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(local))
}

impl Page {
    fn new(rows: usize, sheet: &'static str) -> Self {
        let row = "<div class=row><b><i></i></b></div>";
        let mut dom = ScriptedDom::from_serialized_document(&format!(
            "<html><body><div id=rows>{}</div><aside><b></b></aside></body></html>",
            row.repeat(rows)
        ));
        dom.drain_mutations(&mut Vec::new());
        let mut page = Self {
            dom,
            sheet,
            styles: StyleSet::cambium(&[sheet]),
            states: InteractionStates::default(),
            device: Device::screen(800.0, 600.0),
            session: IncrementalStyle::new(),
            made: 0,
        };
        page.restyle();
        page
    }

    fn restyle(&mut self) -> usize {
        let mut mutations = Vec::new();
        self.dom.drain_mutations(&mut mutations);
        self.session
            .update(
                &self.dom,
                &self.styles,
                &self.device,
                &self.states,
                &mutations,
            )
            .restyled_elements
    }

    fn list(&self) -> NodeId {
        fn find(dom: &ScriptedDom, node: NodeId) -> Option<NodeId> {
            if dom.kind(node) == NodeKind::Element
                && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some("rows")
            {
                return Some(node);
            }
            dom.dom_children(node).find_map(|child| find(dom, child))
        }
        find(&self.dom, self.dom.document()).expect("the list")
    }

    fn row(&self, index: usize) -> NodeId {
        self.dom.dom_children(self.list()).nth(index).expect("row")
    }

    fn insert(&mut self, before: Option<usize>) {
        let row = self.dom.create_element(html("div"));
        self.dom.set_attribute(row, attr("class"), "row");
        let cell = self.dom.create_element(html("b"));
        self.dom.append_child(row, cell);
        let list = self.list();
        match before.map(|index| self.row(index)) {
            Some(before) => self.dom.insert_before(list, row, Some(before)),
            None => self.dom.append_child(list, row),
        }
        self.made += 1;
    }

    fn check(&mut self, step: &str) -> usize {
        let restyled = self.restyle();
        let full = resolve_styles(&self.dom, &self.styles, &self.device, &self.states);
        assert!(
            *self.session.styles() == full,
            "{step} differs with {}",
            self.sheet
        );
        restyled
    }
}

#[test]
fn a_changed_list_is_styled_as_a_new_page_would_be() {
    for sheet in SHEETS {
        let mut page = Page::new(6, sheet);
        page.insert(Some(2));
        page.check("insert");
        page.insert(Some(0));
        page.insert(None);
        page.check("insert at both ends");
        let row = page.row(3);
        page.dom.set_attribute(row, attr("class"), "row on");
        page.check("class");
        let list = page.list();
        let last = page.row(8);
        page.dom.insert_before(list, last, Some(row));
        page.check("move");
        let text = page.dom.create_text("words");
        page.dom.insert_before(list, text, Some(row));
        page.check("insert text");
        page.dom.remove(text);
        page.dom.remove(row);
        page.insert(Some(4));
        page.check("remove and insert");
        while page.dom.dom_children(list).next().is_some() {
            let first = page.row(0);
            page.dom.remove(first);
            page.check("remove the first");
        }
        page.insert(None);
        page.check("insert into an empty list");
    }
}

#[test]
fn an_insert_restyles_only_the_elements_whose_place_matters() {
    for (sheet, expected) in [
        // The new row and its cell.
        (".row:nth-child(1) { width: 5px }", 2),
        // The row that used to follow the one before it is the one after now.
        (".row + .row { width: 5px }", 2),
        (".on + .row b { width: 5px }", 2),
        // Every row after the new one changes sides, and its cells do not.
        (".row:nth-child(odd) { width: 5px }", 2 + 50),
        (".row:nth-child(odd) b { width: 5px }", 2 + 50),
        // Colour is inherited, so the cells follow.
        (".row:nth-child(odd) { color: red }", 2 + 50 * 3),
    ] {
        let mut page = Page::new(100, sheet);
        page.insert(Some(50));
        assert_eq!(page.check("insert"), expected, "{sheet}");
    }
}
