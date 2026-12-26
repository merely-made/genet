use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use genet_scripted_dom::NodeId;
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::cascade::Origin;
use livery::media::{Device, MediaQueryList};
use livery::stylesheet::{RuleEdit, RuleMutationError, Stylesheet};
use script_engine_api::ScriptEngine;
use script_runtime_api::{
    HostState, MediaQueryHandler, Runtime, StyleSheetFacts, StyleSheetHandler, StyleSheetKey,
    StyleSheetOutcome,
};

/// Style sheets that a document has without any element for them. Their keys are their places.
#[derive(Clone, Default)]
pub struct Sheets {
    document: Rc<Cell<Option<u64>>>,
    sheets: Rc<RefCell<Vec<Sheet>>>,
    page: Rc<RefCell<Weak<RefCell<HostState>>>>,
    /// The ids of the elements that the page asked about.
    pub asked: Rc<RefCell<Vec<String>>>,
}

struct Sheet {
    rules: Stylesheet,
    facts: StyleSheetFacts,
    /// The sheets that the imports of the text brought in.
    imported: Vec<StyleSheetKey>,
    is_imported: bool,
    is_held: bool,
}

impl Sheets {
    pub fn new(sheets: &[&str]) -> Self {
        let store = Self::default();
        for text in sheets {
            store.add(text, &[]);
        }
        store
    }

    /// Gives the sheets to the document of a page.
    pub fn install<E: ScriptEngine>(&self, page: &mut Runtime<E>) {
        let document = page.host().borrow().dom.document().raw();
        self.document.set(Some(document));
        *self.page.borrow_mut() = Rc::downgrade(page.host());
        page.set_stylesheet_handler(Box::new(self.clone()));
    }

    /// Adds a sheet after the ones that it imports.
    pub fn add(&self, text: &str, imported: &[(&str, StyleSheetKey)]) -> StyleSheetKey {
        let mut sheets = self.sheets.borrow_mut();
        for (address, sheet) in imported {
            let sheet = &mut sheets[place(*sheet)];
            sheet.is_imported = true;
            sheet.facts.address = Some((*address).to_owned());
        }
        sheets.push(Sheet {
            rules: Stylesheet::parse(text, Origin::Author),
            facts: StyleSheetFacts {
                is_attached: true,
                ..StyleSheetFacts::default()
            },
            imported: imported.iter().map(|(_, sheet)| *sheet).collect(),
            is_imported: false,
            is_held: false,
        });
        sheets.len() as StyleSheetKey - 1
    }

    /// The texts of the rules of a sheet.
    pub fn rules(&self, sheet: StyleSheetKey) -> Vec<String> {
        let sheets = self.sheets.borrow();
        let rules = sheets[place(sheet)].rules.items();
        rules
            .iter()
            .map(|rule| rule.cssom_rule().css_text())
            .collect()
    }

    pub fn is_held(&self, sheet: StyleSheetKey) -> bool {
        self.sheets.borrow()[place(sheet)].is_held
    }

    fn change<T>(&self, sheet: StyleSheetKey, change: impl FnOnce(&mut Sheet) -> T) -> T {
        change(&mut self.sheets.borrow_mut()[place(sheet)])
    }
}

fn place(sheet: StyleSheetKey) -> usize {
    usize::try_from(sheet).expect("a key of this store")
}

impl StyleSheetHandler for Sheets {
    fn sheets_in(&self, root: u64) -> Vec<StyleSheetKey> {
        if self.document.get() != Some(root) {
            return Vec::new();
        }
        let sheets = self.sheets.borrow();
        (0..)
            .zip(sheets.iter())
            .filter(|(_, sheet)| sheet.facts.is_attached && !sheet.is_imported)
            .map(|(key, _)| key)
            .collect()
    }

    fn sheet_of(&self, _owner: u64) -> Option<StyleSheetKey> {
        None
    }

    fn facts(&self, sheet: StyleSheetKey) -> Option<StyleSheetFacts> {
        Some(self.sheets.borrow().get(place(sheet))?.facts.clone())
    }

    /// The attribute `data-sheet` of an element that has a sheet says how it went.
    fn outcome(&self, owner: u64) -> Option<StyleSheetOutcome> {
        let page = self.page.borrow().upgrade()?;
        let page = page.borrow();
        let node = NodeId::from_raw(owner);
        let attribute = |name: &str| {
            let name = LocalName::from(name);
            page.dom.attribute(node, &Namespace::default(), &name)
        };
        self.asked
            .borrow_mut()
            .extend(attribute("id").map(str::to_owned));
        let is_linked = layout_dom_api::links_a_sheet(attribute("rel"))
            && attribute("href").is_some_and(|address| !address.is_empty())
            && attribute("disabled").is_none();
        let has_sheet = page.dom.is_connected(node)
            && layout_dom_api::is_css_type(attribute("type"))
            && (is_linked || layout_dom_api::is_style(&page.dom, node));
        let answer = attribute("data-sheet").filter(|_| has_sheet)?;
        Some(StyleSheetOutcome {
            is_loaded: answer != "missing",
            was_asked_for: answer != "at hand",
        })
    }

    fn set_media(&self, sheet: StyleSheetKey, media: &str) {
        self.change(sheet, |sheet| {
            sheet.facts.media = MediaQueryList::parse(media).to_string();
        });
    }

    fn set_disabled(&self, sheet: StyleSheetKey, disabled: bool) {
        self.change(sheet, |sheet| sheet.facts.is_disabled = disabled);
    }

    fn read(&self, sheet: StyleSheetKey, read: &mut dyn FnMut(&Stylesheet)) {
        if let Some(sheet) = self.sheets.borrow().get(place(sheet)) {
            read(&sheet.rules);
        }
    }

    fn imported_by(&self, sheet: StyleSheetKey, rule: usize) -> Option<StyleSheetKey> {
        let sheets = self.sheets.borrow();
        let sheet = sheets.get(place(sheet))?;
        let (_, import) = sheet.rules.imports().find(|(index, _)| *index == rule)?;
        sheet.imported.get(import.number()).copied()
    }

    fn insert_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<(), RuleMutationError> {
        self.change(sheet, |sheet| {
            sheet.rules.insert_rule_in(group, rule, index)
        })
        .map(drop)
    }

    fn delete_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError> {
        self.change(sheet, |sheet| sheet.rules.delete_rule_in(group, index))
    }

    fn take_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        index: usize,
    ) -> Result<StyleSheetKey, RuleMutationError> {
        let rules = self.change(sheet, |sheet| sheet.rules.take_rule_in(group, index))?;
        let mut sheets = self.sheets.borrow_mut();
        sheets.push(Sheet {
            rules,
            facts: StyleSheetFacts::default(),
            imported: Vec::new(),
            is_imported: false,
            is_held: true,
        });
        Ok(sheets.len() as StyleSheetKey - 1)
    }

    fn edit_rule(&self, sheet: StyleSheetKey, path: &[usize], edit: RuleEdit<'_>) -> bool {
        self.change(sheet, |sheet| sheet.rules.edit_rule(path, edit))
    }

    fn hold(&self, sheet: StyleSheetKey) {
        self.change(sheet, |sheet| sheet.is_held = true);
    }

    fn release(&self, sheet: StyleSheetKey) {
        self.change(sheet, |sheet| sheet.is_held = false);
    }
}

/// A window of 800 by 600 pixels.
struct Window;

impl MediaQueryHandler for Window {
    fn evaluate(&self, query: &str) -> (String, bool) {
        let queries = MediaQueryList::parse(query);
        let matches = queries.matches(&Device::screen(800.0, 600.0));
        (queries.to_string(), matches)
    }

    fn queries(&self, text: &str) -> Vec<String> {
        let queries = MediaQueryList::parse(text);
        queries.queries().iter().map(ToString::to_string).collect()
    }
}

const ATTEMPT: &str = "
    function attempt(run) {
        try { return String(run()); }
        catch (error) { return error instanceof DOMException ? error.name : error.constructor.name; }
    }
    var sheet = document.styleSheets[0], rules = sheet && sheet.cssRules;";

pub fn page<E: ScriptEngine>(sheets: &Sheets) -> Runtime<E> {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.load_dom(&StaticDocument::parse("<!doctype html><body></body>"));
    sheets.install(&mut rt);
    rt.set_media_query_handler(Box::new(Window));
    rt.eval(ATTEMPT).expect("helpers");
    rt
}

pub fn ask<E: ScriptEngine>(rt: &mut Runtime<E>, cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        let value = rt.eval(source).expect(source);
        let value = rt.value_to_string(&value).expect("text");
        assert_eq!(value, *expected, "{source}");
    }
}

pub fn check<E: ScriptEngine>(sheet: &str, cases: &[(&str, &str)]) {
    ask(&mut page::<E>(&Sheets::new(&[sheet])), cases);
}
