use super::*;
use crate::{SemanticTarget, lookup::SemanticState};

fn node(depth: usize, role: &'static str, name: &'static str) -> SemanticNode<'static> {
    SemanticNode {
        target: SemanticTarget::Contributed(0),
        role: Some(role),
        name: Some(name).filter(|name| !name.is_empty()),
        hidden: false,
        authored_key: None,
        opaque_address: None,
        depth,
        state: SemanticState::default(),
    }
}

/// Two dialogs, a list and what was just said.
fn page() -> Vec<SemanticNode<'static>> {
    let mut page = vec![
        node(0, "document", ""),
        node(1, "dialog", "Settings"),
        node(2, "heading", "Settings"),
        node(2, "group", ""),
        node(3, "checkbox", "Show hidden"),
        node(3, "checkbox", "Show all"),
        node(2, "button", "Save"),
        node(1, "dialog", "Discard \"notes\"?"),
        node(2, "button", "Save"),
        node(2, "button", "Save as  copy"),
        node(1, "status", ""),
        node(2, "label", "3 files"),
        node(2, "label", "saved"),
        node(1, "cell", "Tide"),
    ];
    page[2].state.level = Some(2);
    page[4].state.checked = Some(Toggled::On);
    page[5].state.checked = Some(Toggled::Mixed);
    page[6].state.disabled = true;
    page[8].authored_key = Some("discard.save");
    page[9].state.value = Some("40");
    page[9].state.number = Some(40.0);
    page
}

fn all(text: &str) -> Vec<usize> {
    let (locator, rest) = Locator::parse(text).expect(text);
    assert_eq!(rest, "", "{text}");
    locator.all(&page())
}

#[test]
fn a_control_is_found_by_role_name_state_and_place() {
    let cases: [(&str, &[usize]); 27] = [
        ("button", &[6, 8, 9]),
        (r#"button "Save""#, &[6, 8]),
        (r#"button "save""#, &[]),
        (r#"button ~"SAVE""#, &[6, 8, 9]),
        (r#"button "Save as copy""#, &[9]),
        (r#"~"s""#, &[1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
        (r#"button "Save" [disabled]"#, &[6]),
        (r#"button "Save" [disabled=false]"#, &[8]),
        (r#"button "Save" in dialog "Settings""#, &[6]),
        (r#"button in dialog "Discard \"notes\"?""#, &[8, 9]),
        (r#"button [nth=2]"#, &[8]),
        (r#"button [nth=4]"#, &[]),
        (r#"button in dialog [nth=2]"#, &[8, 9]),
        (r#"button [nth=2] in dialog [nth=2]"#, &[9]),
        ("checkbox [checked]", &[4]),
        ("checkbox [checked=mixed]", &[5]),
        ("checkbox [checked=false]", &[]),
        ("checkbox in group in dialog", &[4, 5]),
        ("group in checkbox", &[]),
        ("heading [level=2]", &[2]),
        ("heading [level=1]", &[]),
        ("[key=discard.save]", &[8]),
        ("[value=40]", &[9]),
        ("[value=40.0]", &[9]),
        (r#"status "3 files saved""#, &[10]),
        ("gridcell", &[13]),
        ("cell", &[13]),
    ];
    for (text, wanted) in cases {
        assert_eq!(all(text), wanted, "{text}");
    }
}

#[test]
fn what_is_hidden_is_not_found() {
    let mut page = page();
    page[8].hidden = true;
    let button = Locator::role("button").named("Save");
    assert_eq!(button.all(&page), [6]);
    assert_eq!(button.nearness(&page, 8), 0);
}

#[test]
fn a_locator_reads_as_it_was_written() {
    for text in [
        "button",
        r#"button "Save""#,
        r#"surface:dock button ~"sa\"ve\\" [pressed=mixed] [disabled] [nth=2] in dialog "Settings" in main"#,
        r#"[focused] [level=3] [value="a ] b"] [key="x y"]"#,
        r#"option [checked=false] [selected=false] [expanded]"#,
    ] {
        let (locator, rest) = Locator::parse(text).expect(text);
        assert_eq!((locator.to_string().as_str(), rest), (text, ""));
    }
    let (locator, rest) = Locator::parse(r#"textbox "Name" with in quotes "a""#).unwrap();
    assert_eq!(locator, Locator::role("textbox").named("Name"));
    assert_eq!(rest, r#"with in quotes "a""#);
}

#[test]
fn what_names_no_control_says_why() {
    for (text, why) in [
        ("", "a control is named by"),
        ("buton \"Save\"", "\"buton\" is no role"),
        ("button \"Save", "isn't closed"),
        ("button ~", "~ wants"),
        ("button [checked=maybe]", "[checked=maybe] can't be"),
        ("button [level=0]", "[level=0] can't be"),
        ("button [nth]", "[nth=] can't be"),
        ("button [value]", "[value] wants a value"),
        ("button [bold]", "[bold] is nothing"),
        ("button [checked", "isn't closed"),
        ("button in", "a control is named by"),
        ("surface: button", "surface: wants a name"),
    ] {
        let refused = Locator::parse(text).expect_err(text);
        assert!(refused.contains(why), "{text}: {refused}");
    }
}

#[test]
fn a_node_is_described_as_a_script_would_name_it() {
    let page = page();
    let said = |at| describe(&page, at);
    assert_eq!(said(6), r#"button "Save" [disabled] in dialog "Settings""#);
    assert_eq!(
        said(5),
        r#"checkbox "Show all" [checked=mixed] in dialog "Settings""#
    );
    assert_eq!(
        said(9),
        r#"button "Save as copy" in dialog "Discard \"notes\"?""#
    );
    assert_eq!(said(10), r#"status "3 files saved""#);
    for at in [4, 5, 6, 8, 9, 10, 13] {
        let (locator, _) = Locator::parse(&said(at)).expect("it can be read again");
        assert_eq!(locator.all(&page), [at], "{locator}");
    }
}

#[test]
fn an_outline_shows_what_lies_in_what() {
    let mut page = page();
    page[3].role = None;
    page[12].hidden = true;
    let outline = outline(&page[1..13]).join("\n");
    let wanted = r#"
dialog "Settings"
  heading "Settings"
  checkbox "Show hidden" [checked]
  checkbox "Show all" [checked=mixed]
  button "Save" [disabled]
dialog "Discard \"notes\"?"
  button "Save"
  button "Save as copy"
status "3 files saved"
  label "3 files""#;
    assert_eq!(outline, wanted.trim_start());
}

#[test]
fn what_comes_closest_is_named_first() {
    let page = page();
    let nearest = |text: &str| {
        let (locator, _) = Locator::parse(text).unwrap();
        let mut near: Vec<_> = (0..page.len())
            .map(|at| (locator.nearness(&page, at), at))
            .filter(|(near, _)| *near > 0)
            .collect();
        near.sort_by_key(|(near, _)| std::cmp::Reverse(*near));
        near.into_iter().map(|(_, at)| at).collect::<Vec<_>>()
    };
    assert_eq!(nearest(r#"button "Save copy""#), [6, 8, 9]);
    assert_eq!(nearest(r#"link "Save""#), [6, 8, 9, 10]);
    assert_eq!(nearest(r#"checkbox "Hidden""#), [4, 5]);
    assert!(nearest(r#"slider "Volume""#).is_empty());
}
