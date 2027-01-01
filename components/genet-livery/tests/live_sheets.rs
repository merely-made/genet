use std::cell::RefCell;
use std::collections::HashMap;

use genet_document_resources::{ResourceLimits, RetainedResourceResolution};
use genet_host_api::{ResourceFetchResponse, ResourceFetcher, ResourceRequest};
use genet_livery::{AuthorStylesheet, Device, InteractionStates, StyleSet, resolve_styles};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, QualName};
use livery::PropertyId;

/// The files of a site by their paths, and the paths that were asked for.
struct Site {
    files: HashMap<&'static str, &'static str>,
    asked: RefCell<Vec<String>>,
}

impl ResourceFetcher for Site {
    fn fetch_request(&self, _request: &ResourceRequest) -> Option<ResourceFetchResponse> {
        None
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let path = url.strip_prefix("https://site.test/")?;
        self.asked.borrow_mut().push(path.to_owned());
        let file = self.files.get(path)?;
        Some(file.as_bytes().to_vec())
    }
}

/// A page whose sheets follow its elements, as they do for a page with scripts.
struct Page {
    dom: ScriptedDom,
    address: &'static str,
    site: Site,
    loader: RetainedResourceResolution,
    styles: StyleSet,
    failed: Vec<u64>,
}

impl Page {
    fn open(markup: &str, files: &[(&'static str, &'static str)]) -> Self {
        let site = Site {
            files: files.iter().copied().collect(),
            asked: RefCell::default(),
        };
        let mut page = Self {
            dom: ScriptedDom::from_serialized_document(markup),
            address: "https://site.test/one/page.html",
            site,
            loader: RetainedResourceResolution::scripted(),
            styles: StyleSet::page_resources(&[]),
            failed: Vec::new(),
        };
        page.turn();
        page
    }

    /// Reads again what has changed, and gives the paths that were asked for.
    fn turn(&mut self) -> Vec<String> {
        let mut changes = Vec::new();
        self.dom.drain_mutations(&mut changes);
        let address = Some(self.address);
        self.loader.observe_mutations(&self.dom, address, &changes);
        let limits = ResourceLimits::default();
        let resources = self
            .loader
            .reconcile(&self.dom, address, &self.site, limits);
        self.styles.replace_author_sheets(&resources.stylesheets);
        self.failed.clone_from(&resources.failed_sheet_owners);
        self.site.asked.take()
    }

    fn node(&self, id: &str) -> NodeId {
        let found = self.dom.element_by_id(self.dom.document(), id);
        found.expect("an element with the id")
    }

    fn add(&mut self, name: &str, attributes: &[(&str, &str)]) -> NodeId {
        let node = self
            .dom
            .create_element(name_of(name, "http://www.w3.org/1999/xhtml"));
        for (name, value) in attributes {
            self.dom.set_attribute(node, name_of(name, ""), value);
        }
        let body = self.node("body");
        self.dom.append_child(body, node);
        node
    }

    fn set(&mut self, id: &str, attribute: &str, value: &str) {
        let node = self.node(id);
        self.dom.set_attribute(node, name_of(attribute, ""), value);
    }

    fn key_of(&self, node: NodeId) -> Option<u64> {
        let mut sheets = self.styles.document_sheets();
        let sheet = sheets.find(|sheet| sheet.owner_node() == Some(node.raw()));
        sheet.map(AuthorStylesheet::key)
    }

    fn key(&self, id: &str) -> u64 {
        self.key_of(self.node(id)).expect("a sheet of the element")
    }

    /// Inserts a rule the way a script does.
    fn insert(&mut self, sheet: u64, rule: &str, index: usize) {
        let place = self.styles.insert_cssom_rule(sheet, &[], rule, index);
        let place = place.expect("a rule that may stand there");
        if let Some(wanted) = self.styles.wanted_import(sheet, place) {
            let sheets = &mut self.loader;
            sheets.add_import(wanted.owner, wanted.place, wanted.rule, &wanted.address);
        }
    }

    /// The values of `z-index` and `order` of the paragraph.
    fn values(&self) -> [String; 2] {
        let (device, states) = (Device::screen(800.0, 600.0), InteractionStates::default());
        let styles = resolve_styles(&self.dom, &self.styles, &device, &states);
        let styles = styles.get(self.node("p")).expect("styles of the paragraph");
        [PropertyId::ZIndex, PropertyId::Order].map(|property| styles.get(property).to_css_string())
    }
}

fn name_of(local: &str, namespace: &str) -> QualName {
    QualName::new(None, namespace.into(), LocalName::from(local))
}

#[test]
fn sheets_keep_their_rules_and_their_base_when_the_page_moves() {
    let mut page = Page::open(
        "<body id=body><style id=s>p { z-index: 1 }</style>\
         <link id=l rel=stylesheet href=a.css><p id=p>",
        &[
            ("one/a.css", "p { order: 1 }"),
            ("one/b.css", "p { order: 3 !important }"),
            ("two/a.css", "p { order: 4 }"),
        ],
    );
    let keys = [page.key("s"), page.key("l")];
    page.insert(keys[0], "p { z-index: 2 }", 1);
    page.insert(keys[1], "p { order: 2 }", 1);
    page.address = "https://site.test/two/page.html";
    assert!(page.turn().is_empty(), "nothing is loaded again");
    assert_eq!([page.key("s"), page.key("l")], keys);
    assert_eq!(page.values(), ["2", "2"]);

    page.insert(keys[0], "@import 'b.css';", 0);
    assert_eq!(page.turn(), ["one/b.css"]);
    page.add("link", &[("rel", "stylesheet"), ("href", "a.css")]);
    assert_eq!(page.turn(), ["two/a.css"]);
    assert_eq!([page.key("s"), page.key("l")], keys);
    assert_eq!(page.values(), ["2", "3"]);
}

#[test]
fn an_element_that_is_read_again_gets_another_sheet() {
    let mut page = Page::open(
        "<body id=body><style id=s>p { z-index: 1 }</style>\
         <link id=l rel=stylesheet href=a.css><p id=p>",
        &[("one/a.css", "p { order: 1 }")],
    );
    let mut changed = |change: &mut dyn FnMut(&mut Page), id: &str| {
        let sheet = page.key(id);
        page.insert(sheet, "p { z-index: 9 !important }", 1);
        change(&mut page);
        let asked = page.turn().len();
        (page.key(id) != sheet, page.values()[0] != "9", asked)
    };
    let is_new = (true, true, 0);
    let is_kept = (false, false, 0);
    let mut comment = None;
    assert_eq!(changed(&mut |_| (), "s"), is_kept);
    let add_comment = &mut |page: &mut Page| {
        let (node, style) = (page.dom.create_comment("one"), page.node("s"));
        page.dom.append_child(style, node);
        comment = Some(node);
    };
    assert_eq!(changed(add_comment, "s"), is_new);
    let comment = comment.expect("a comment");
    let change_comment = &mut |page: &mut Page| page.dom.set_text_content(comment, "two");
    assert_eq!(changed(change_comment, "s"), is_new);
    assert_eq!(changed(&mut |page| page.dom.remove(comment), "s"), is_new);
    let same_text = &mut |page: &mut Page| {
        page.dom
            .set_text_content(page.node("s"), "p { z-index: 1 }");
    };
    assert_eq!(changed(same_text, "s"), is_new);
    assert_eq!(
        changed(&mut |page| page.set("s", "media", "screen"), "s"),
        is_kept
    );
    let mv = &mut |page: &mut Page| {
        let (body, style) = (page.node("body"), page.node("s"));
        page.dom.append_child(body, style);
    };
    assert_eq!(changed(mv, "s"), is_new);

    assert_eq!(
        changed(&mut |page| page.set("l", "href", "a.css"), "l"),
        is_kept
    );
    assert_eq!(
        changed(&mut |page| page.set("l", "media", "all"), "l"),
        is_kept
    );
    let elsewhere = &mut |page: &mut Page| page.set("l", "href", "./a.css");
    assert_eq!(changed(elsewhere, "l"), (true, true, 1));
}

#[test]
fn inserted_imports_count_where_they_stand() {
    let mut page = Page::open(
        "<body id=body><style id=s>@import 'a.css'; b {}</style><p id=p>",
        &[
            ("one/a.css", "p { z-index: 1 }"),
            ("one/b.css", "p { z-index: 2 }"),
            ("one/c.css", "p { z-index: 3; order: 3 }"),
        ],
    );
    let sheet = page.key("s");
    page.insert(sheet, "@import 'b.css';", 1);
    assert_eq!(page.turn(), ["one/b.css"]);
    assert_eq!(page.values(), ["2", "0"]);
    page.insert(sheet, "@import 'c.css' screen;", 0);
    assert_eq!(page.turn(), ["one/c.css"]);
    assert_eq!(page.values(), ["2", "3"]);
    let imported = [0, 1, 2, 3].map(|index| page.styles.cssom_imported_sheet(sheet, index));
    assert!(imported[..3].iter().all(Option::is_some) && imported[3].is_none());
    page.styles
        .delete_cssom_rule(sheet, &[], 2)
        .expect("the import of b");
    assert_eq!(page.values(), ["1", "3"]);
    for (rule, index) in [
        ("@import 'd.css' supports(display: nonsense);", 0),
        ("@import '';", 0),
        ("p { z-index: 4 }", 4),
    ] {
        page.insert(sheet, rule, index);
        assert!(page.turn().is_empty(), "{rule}");
    }
    assert_eq!(page.values(), ["4", "3"]);
    assert_eq!(page.key("s"), sheet);
}

#[test]
fn an_imported_sheet_loads_the_imports_that_it_gets() {
    let mut page = Page::open(
        "<body id=body><style id=s>@import 'css/outer.css';</style><p id=p>",
        &[
            ("one/css/outer.css", "p { z-index: 1 }"),
            ("one/css/inner.css", "p { z-index: 2; order: 2 }"),
            ("one/last.css", "p { order: 5 }"),
        ],
    );
    let sheet = page.key("s");
    let outer = page.styles.cssom_imported_sheet(sheet, 0);
    let outer = outer.expect("the imported sheet");
    page.insert(outer, "p { z-index: 3 }", 1);
    page.insert(outer, "@import 'inner.css';", 0);
    assert_eq!(page.turn(), ["one/css/inner.css"]);
    assert_eq!(page.values(), ["3", "2"]);
    page.insert(sheet, "@import 'last.css';", 1);
    assert_eq!(page.turn(), ["one/last.css"]);
    assert_eq!(page.values(), ["3", "5"]);
    assert_eq!(page.styles.cssom_imported_sheet(sheet, 0), Some(outer));
}

#[test]
fn the_loader_knows_whose_sheets_are_missing() {
    let mut page = Page::open(
        "<body id=body><link id=there rel=stylesheet href=a.css>\
         <link id=missing rel=stylesheet href=no.css>\
         <style id=s>@import 'more.css'; @import '';</style><style id=t></style><p id=p>",
        &[("one/a.css", ""), ("one/more.css", "@import 'no.css';")],
    );
    let [missing, first, second] = ["missing", "s", "t"].map(|id| page.node(id).raw());
    assert_eq!(page.failed, [missing, first]);
    let sheet = page.key("t");
    page.insert(sheet, "@import 'no.css';", 0);
    assert_eq!(
        page.turn(),
        ["one/no.css"],
        "what wasn't there is asked for again"
    );
    assert_eq!(page.failed, [missing, first, second]);
    page.dom.set_text_content(page.node("s"), "p {}");
    page.set("missing", "href", "a.css");
    page.turn();
    assert_eq!(page.failed, [second]);
}
