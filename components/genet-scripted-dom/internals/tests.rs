use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, QualName, ValidityState};

use super::OwnValue;
use crate::{CustomElementState, FormEntryValue, NodeId, ReactionCandidate, ScriptedDom};

struct Page(ScriptedDom);

impl Page {
    fn new(source: &str) -> Self {
        let mut dom = ScriptedDom::from_document_source(
            source,
            crate::document_format::DocumentFormat::default(),
        );
        dom.set_reaction_recording(true);
        Self(dom)
    }

    fn by(&self, id: &str) -> NodeId {
        self.0
            .element_by_id(self.0.document(), id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    fn define(&mut self, id: &str) -> NodeId {
        let id = self.by(id);
        self.0.become_form_control(id);
        self.0
            .set_custom_element_state(id, CustomElementState::Custom);
        id
    }

    fn put(&mut self, id: &str, name: &str, value: Option<&str>) {
        let id = self.by(id);
        let name = QualName::new(None, markup5ever::ns!(), LocalName::from(name));
        match value {
            Some(value) => self.0.set_attribute(id, name, value),
            None => self.0.remove_attribute(id, name),
        }
    }

    fn told(&mut self) -> Vec<String> {
        let name = |dom: &ScriptedDom, id: NodeId| {
            dom.attribute(id, &markup5ever::ns!(), &LocalName::from("id"))
                .unwrap_or("?")
                .to_owned()
        };
        let candidates = self.0.take_reaction_candidates();
        candidates
            .into_iter()
            .filter_map(|candidate| match candidate {
                ReactionCandidate::FormChanged { node, form } => Some(format!(
                    "{} in {}",
                    name(&self.0, node),
                    form.map_or("none".to_owned(), |form| name(&self.0, form))
                )),
                ReactionCandidate::DisabledChanged { node, is_disabled } => Some(format!(
                    "{} {}",
                    name(&self.0, node),
                    if is_disabled { "off" } else { "on" }
                )),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_control_hears_which_form_holds_it() {
    let mut page =
        Page::new("<form id=f><x-a id=a></x-a></form><x-a id=b form=g></x-a><form id=h></form>");
    let (a, b) = (page.define("a"), page.define("b"));
    assert_eq!(page.told(), ["a in f"]);
    page.put("h", "id", Some("g"));
    assert_eq!(page.told(), ["b in g"]);
    page.put("b", "form", None);
    page.put("a", "form", Some("g"));
    assert_eq!(page.told(), ["b in none", "a in g"]);
    let form = page.by("f");
    page.0.append_child(form, b);
    page.0.remove(a);
    assert_eq!(page.told(), ["b in f", "a in none"]);
    assert_eq!(page.0.form_elements(form), [b]);
    page.0.append_child(form, b);
    assert_eq!(page.told(), Vec::<String>::new());
}

#[test]
fn a_control_hears_when_it_is_switched_off() {
    let mut page = Page::new(
        "<fieldset id=o><legend id=l><x-a id=a></x-a></legend><x-a id=b></x-a></fieldset><x-a id=c disabled></x-a>",
    );
    for id in ["a", "b", "c"] {
        page.define(id);
    }
    assert_eq!(page.told(), ["c off"]);
    page.put("o", "disabled", Some(""));
    assert_eq!(page.told(), ["b off"]);
    page.put("b", "disabled", Some(""));
    assert_eq!(page.told(), Vec::<String>::new());
    let (legend, inner) = (page.by("l"), page.by("a"));
    page.0.append_child(page.by("o"), inner);
    assert_eq!(page.told(), ["a off"]);
    page.0.append_child(legend, inner);
    page.put("o", "disabled", None);
    page.put("b", "disabled", None);
    assert_eq!(page.told(), ["a on", "b on"]);
}

#[test]
fn a_form_sends_the_values_of_its_own_controls() {
    let mut page = Page::new(
        "<form id=f><x-a id=a name=n></x-a><x-a id=b></x-a><x-a id=c name=m disabled></x-a></form>",
    );
    for id in ["a", "b", "c"] {
        let id = page.define(id);
        let text = FormEntryValue::Text(format!("{}", id.raw()));
        page.0.set_own_value(id, Some(OwnValue::One(text)));
    }
    let form = page.by("f");
    let sent = |page: &Page| -> Vec<String> {
        let entries = page
            .0
            .form_submission_entries_for_captured_submitter(form, None, "UTF-8", (0, 0))
            .expect("entries");
        entries.into_iter().map(|entry| entry.name).collect()
    };
    assert_eq!(sent(&page), ["n"]);
    let (a, b) = (page.by("a"), page.by("b"));
    let pair = ["x", "y"].map(|name| crate::FormEntry {
        name: name.to_owned(),
        value: FormEntryValue::Text(String::new()),
    });
    page.0
        .set_own_value(b, Some(OwnValue::Entries(pair.to_vec())));
    assert_eq!(sent(&page), ["n", "x", "y"]);
    page.0.set_own_value(a, None);
    assert_eq!(sent(&page), ["x", "y"]);
}

#[test]
fn a_control_is_as_valid_as_it_says() {
    let mut page = Page::new("<form id=f><x-a id=a></x-a></form>");
    let id = page.by("a");
    assert!(page.0.form_control_validity(id).is_none());
    page.define("a");
    let holds = |page: &Page| {
        let validity = page.0.form_control_validity(id).expect("validity");
        (validity.will_validate, validity.flags.valid())
    };
    assert_eq!(holds(&page), (true, true));
    let flags = ValidityState {
        custom_error: true,
        ..ValidityState::default()
    };
    page.0.set_own_validity(id, flags, "no");
    assert_eq!(holds(&page), (true, false));
    page.put("a", "readonly", Some(""));
    assert_eq!(holds(&page), (false, false));
    page.0.set_own_state(id, "open", true);
    assert!(page.0.has_own_state(id, "open") && !page.0.has_own_state(id, "Open"));
}
