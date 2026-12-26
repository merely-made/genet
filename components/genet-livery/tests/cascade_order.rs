use std::collections::HashMap;

use genet_document_resources::{
    Destination, ResourceLimits, ResourceResponse, StylesheetOwner, resolve_responses_with_limits,
};
use genet_livery::{Device, InteractionStates, StylePlane, StyleSet, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};
use livery::stylesheet::{RuleEdit, RuleMutationError};

type Id = <StaticDocument as LayoutDom>::NodeId;

fn named_elements(dom: &StaticDocument) -> HashMap<String, Id> {
    let mut found = HashMap::new();
    let mut pending = vec![dom.document()];
    pending.extend(dom.shadow_roots());
    while let Some(at) = pending.pop() {
        if dom.kind(at) == NodeKind::Element
            && let Some(id) = dom.attribute(at, &Namespace::from(""), &LocalName::from("id"))
        {
            found.insert(id.to_owned(), at);
        }
        pending.extend(dom.dom_children(at));
    }
    found
}

fn value(styles: &StylePlane<Id>, element: Id, property: &str) -> String {
    let value = if property.starts_with("--") {
        styles
            .custom_properties(element)
            .and_then(|custom| custom.get(property).cloned())
    } else {
        styles.computed_style(element, property)
    };
    value.unwrap_or_default()
}

fn data_address(url: &str, _: Destination) -> Option<ResourceResponse> {
    let encoded = url.strip_prefix("data:text/css,")?;
    let mut parts = encoded.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        bytes.push(u8::from_str_radix(&part[..2], 16).ok()?);
        bytes.extend_from_slice(&part.as_bytes()[2..]);
    }
    Some(ResourceResponse::new(url, bytes).with_content_type("text/css"))
}

struct Page {
    dom: StaticDocument,
    styles: StyleSet,
    elements: HashMap<String, Id>,
}

impl Page {
    fn open(html: &str) -> Self {
        let dom = StaticDocument::parse(html);
        let limits = ResourceLimits::default();
        let resources = resolve_responses_with_limits(&dom, None, &mut data_address, limits);
        Self {
            styles: StyleSet::page_resources(&resources.stylesheets),
            elements: named_elements(&dom),
            dom,
        }
    }

    /// Adds every value that isn't the expected one to `wrong`.
    fn compare(&self, expected: &str, page: &str, wrong: &mut Vec<String>) {
        let device = Device::screen(800.0, 600.0);
        let states = InteractionStates::default();
        let styles = resolve_styles(&self.dom, &self.styles, &device, &states);
        for expected in expected.split(" | ") {
            let mut parts = expected.splitn(3, ' ');
            let (id, property) = (parts.next().unwrap(), parts.next().unwrap());
            let expected = parts.next().unwrap_or_default();
            let got = value(&styles, self.elements[id], property);
            if got != expected {
                wrong.push(format!(
                    "{id} {property}: {got}, Chromium {expected}\n    {page}"
                ));
            }
        }
    }

    /// A place is the `id` of a `<style>`, the imports from there, `@` and the way to a rule.
    fn find(&self, place: &str) -> Option<(u64, Vec<usize>)> {
        let (sheet, path) = place.split_once('@').unwrap_or((place, ""));
        let mut imports = sheet.split('/');
        let owner = self.dom.opaque_id(self.elements[imports.next()?]);
        let sheet = self.styles.author_sheets().iter().find(|sheet| {
            sheet.owner_node() == Some(owner) && sheet.owner() != StylesheetOwner::Imported
        });
        let sheet = imports.try_fold(sheet?.key(), |sheet, import| {
            self.styles
                .cssom_imported_sheet(sheet, import.parse().unwrap())
        });
        let steps = path.split('.').filter(|step| !step.is_empty());
        Some((sheet?, steps.map(|step| step.parse().unwrap()).collect()))
    }

    fn edit(&mut self, place: &str, action: &str, index: usize, text: &str) -> &'static str {
        let Some((sheet, path)) = self.find(place) else {
            return "nothing there";
        };
        let styles = &mut self.styles;
        let result = match action {
            "delete" => styles.delete_cssom_rule(sheet, &path, index),
            "insert" => styles
                .insert_cssom_rule(sheet, &path, text, index)
                .map(drop),
            _ => {
                let edit = match action {
                    "media" => RuleEdit::Media(text),
                    "select" => RuleEdit::Selector(text),
                    "style" => RuleEdit::Declarations(text),
                    _ => {
                        match action {
                            "sheet-media" => styles.set_cssom_sheet_media(sheet, text),
                            "disabled" => styles.set_cssom_sheet_disabled(sheet, true),
                            "enabled" => styles.set_cssom_sheet_disabled(sheet, false),
                            _ => panic!("{action}"),
                        }
                        return "ok";
                    },
                };
                styles.edit_cssom_rule(sheet, &path, edit);
                Ok(())
            },
        };
        match result {
            Ok(()) => "ok",
            Err(RuleMutationError::IndexSize) => "IndexSizeError",
            Err(RuleMutationError::Syntax(_)) => "SyntaxError",
            Err(RuleMutationError::Hierarchy) => "HierarchyRequestError",
            Err(RuleMutationError::InvalidState) => "InvalidStateError",
        }
    }
}

fn assert_none(wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The pages are random, the values are Chromium's.
#[test]
fn random_pages_cascade_as_in_chromium() {
    let lines: Vec<_> = include_str!("fixtures/cascade_pages.txt").lines().collect();
    let mut wrong = Vec::new();
    for page in lines.chunks(2) {
        let [html, expected] = page else {
            panic!("a page without values");
        };
        Page::open(html).compare(expected, html, &mut wrong);
    }
    assert_none(&wrong);
}

/// The pages import sheets, and scripts have edited them.
#[test]
fn edited_sheets_cascade_as_in_chromium() {
    let lines: Vec<_> = include_str!("fixtures/sheet_edits.txt").lines().collect();
    let mut wrong = Vec::new();
    for page in lines.chunks(3) {
        let [html, edits, expected] = page else {
            panic!("a page without edits or values");
        };
        let mut page = Page::open(html);
        let whole = format!("{html}\n    {edits}");
        for step in edits.split(" || ").filter(|step| !step.is_empty()) {
            let mut parts = step.splitn(5, ' ');
            let mut part = || parts.next().unwrap();
            let (place, action, index, outcome, text) = (part(), part(), part(), part(), part());
            let got = page.edit(place, action, index.parse().unwrap(), text);
            if got != outcome {
                wrong.push(format!("{step}: {got}, Chromium {outcome}\n    {whole}"));
            }
        }
        page.compare(expected, &whole, &mut wrong);
    }
    assert_none(&wrong);
}
