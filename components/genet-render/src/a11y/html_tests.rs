//! What HTML's own elements say without a word of ARIA.
use accesskit::Role as NativeRole;
use document_session_api::{
    DocumentA11yAction as Action, DocumentA11yAutoComplete as Complete, DocumentA11yCount as Count,
    DocumentA11yInvalid as Invalid, DocumentA11yRole as Role, DocumentA11yToggled as Toggled,
};
use layout_dom_api::LayoutDomMut;

use super::A11yUpdate;
use super::table_fixture::{attr, by_id};
use super::test_host::Host;
use super::test_page::page;

fn name<'a>(page: &'a Host, id: &str) -> &'a str {
    page.read(id).name.as_deref().unwrap_or_default()
}

/// What an update changed, among the elements with these ids.
fn changed<'a>(page: &Host, update: &A11yUpdate, ids: &[&'a str]) -> Vec<&'a str> {
    let A11yUpdate::Patched { changed, .. } = update else {
        panic!("rebuilt: {:?}", page.session.refusal());
    };
    let ids = ids.iter().copied();
    ids.filter(|id| changed.contains(&page.id(id))).collect()
}

#[test]
fn a_range_says_where_it_stands() {
    const NONE: Option<f64> = None;
    let some = Some;
    for (tag, attributes, numbers) in [
        (
            "input",
            "type=range",
            [some(50.0), some(0.0), some(100.0), some(1.0)],
        ),
        (
            "input",
            "type=range min=10 max=20 value=99 step=2.5",
            [some(20.0), some(10.0), some(20.0), some(2.5)],
        ),
        (
            "input",
            "type=range min=10 max=5 step=any",
            [some(10.0), some(10.0), some(10.0), NONE],
        ),
        (
            "input",
            "type=number value=4 min=1 aria-valuenow=9",
            [some(4.0), some(1.0), NONE, some(1.0)],
        ),
        (
            "input",
            "type=number step=-1",
            [NONE, NONE, NONE, some(1.0)],
        ),
        ("meter", "", [some(0.0), some(0.0), some(1.0), NONE]),
        (
            "meter",
            "value=7 max=5",
            [some(5.0), some(0.0), some(5.0), NONE],
        ),
        ("progress", "", [NONE, some(0.0), some(1.0), NONE]),
        (
            "progress",
            "value=3 max=10",
            [some(3.0), some(0.0), some(10.0), NONE],
        ),
        (
            "progress",
            "value=x max=-1",
            [some(0.0), some(0.0), some(1.0), NONE],
        ),
    ] {
        let page = page(&format!("<{tag} id=t {attributes}></{tag}>"));
        let read = page.read("t");
        let now = [
            read.numeric_value,
            read.numeric_minimum,
            read.numeric_maximum,
            read.numeric_step,
        ];
        assert_eq!(now, numbers, "{tag} {attributes}");
    }
}

#[test]
fn html_wins_over_aria_where_it_knows_better() {
    let page = page(
        "<input id=on type=checkbox checked aria-checked=false>\
         <input id=off type=radio aria-checked=true>\
         <select multiple id=list><option id=one selected aria-selected=false>1</option></select>\
         <input id=need required aria-required=false><input id=wall disabled aria-disabled=false>\
         <input id=field placeholder=Hint aria-placeholder=Other>",
    );
    assert_eq!(page.read("on").state.checked, Some(true));
    assert_eq!(page.read("off").state.checked, Some(false));
    assert_eq!(page.read("one").state.selected, Some(true));
    assert!(page.read("list").state.multiselectable);
    assert!(page.read("need").state.required);
    assert!(page.read("wall").state.disabled);
    assert_eq!(page.read("field").placeholder.as_deref(), Some("Hint"));
}

#[test]
fn a_box_can_be_neither_on_nor_off_and_a_switch_cant() {
    let mut page = page("<input id=t type=checkbox><input id=s type=checkbox switch>");
    let [box_, switch] = ["t", "s"].map(|id| by_id(&page.dom, id));
    page.admitted(|dom| {
        dom.set_input_indeterminate(box_, true);
        dom.set_input_indeterminate(switch, true);
    });
    let state = page.read("t").state;
    assert_eq!((state.checked, state.toggled), (None, Some(Toggled::Mixed)));
    let switch = page.read("s");
    assert_eq!(
        (switch.role, switch.state.checked),
        (Role::Switch, Some(false))
    );
}

#[test]
fn a_name_goes_without_what_is_taken_out_however_it_looks() {
    let unseen = "style='visibility:hidden'>x<i style='visibility:visible'>y</i></span></button>";
    for (taken_out, expected) in [
        ("", "Save y"),
        ("aria-hidden=true", "Save"),
        ("inert", "Save"),
    ] {
        let page = page(&format!("<button id=t>Save <span {taken_out} {unseen}"));
        assert_eq!(name(&page, "t"), expected, "{taken_out}");
    }
}

#[test]
fn a_password_is_never_said() {
    let page = page(
        "<label>Key <input id=t type=password value=hunter2></label>\
         <div role=button id=b>Unlock <input type=password value=hunter2></div>\
         <div role=button id=c aria-labelledby=t aria-describedby=t></div>",
    );
    let read = page.read("t");
    assert_eq!((read.role, read.state.secret), (Role::TextField, true));
    assert_eq!((read.value.as_deref(), name(&page, "t")), (None, "Key"));
    assert_eq!((name(&page, "b"), name(&page, "c")), ("Unlock", "Key"));
    assert_eq!(page.native("t").role(), NativeRole::PasswordInput);
    let said = format!("{:?}", page.session.projection());
    assert!(!said.contains("hunter2"));
}

#[test]
fn a_field_is_wrong_once_someone_has_been_at_it() {
    let mut page = page("<input id=t required><input id=u required aria-invalid=false>");
    assert_eq!(page.read("t").state.invalid, None);
    for id in ["t", "u"] {
        let field = by_id(&page.dom, id);
        page.admitted(|dom| {
            dom.begin_form_control_user_edit(field);
            dom.set_form_control_user_value(field, "x", None, None);
            dom.commit_form_control_user_edit(field);
        });
        page.admitted(|dom| {
            dom.set_form_control_value(field, "").expect("a text field");
        });
    }
    assert_eq!(page.read("t").state.invalid, Some(Invalid::True));
    assert_eq!(page.read("u").state.invalid, None);
}

#[test]
fn a_summary_opens_its_details() {
    let mut page = page(
        "<details id=d><summary id=s>More</summary><summary id=other>Not this</summary>Text\
         </details><summary id=lone>Lone</summary>",
    );
    let summary = page.read("s");
    assert_eq!(
        (summary.role, summary.state.expanded),
        (Role::Button, Some(false))
    );
    assert!(summary.actions.contains(&Action::Click));
    assert!(summary.actions.contains(&Action::Focus));
    for id in ["other", "lone"] {
        assert_eq!(page.read(id).role, Role::Label, "{id}");
    }
    let details = by_id(&page.dom, "d");
    let update = page.admitted(|dom| dom.set_attribute(details, attr("open"), ""));
    assert_eq!(page.read("s").state.expanded, Some(true));
    assert_eq!(
        changed(&page, &update, &["d", "s", "other", "lone"]),
        ["d", "s"]
    );
    let words = |page: &Host| {
        let nodes = page.session.projection();
        let mut names = nodes.nodes().iter().filter_map(|node| node.name.clone());
        names.any(|name| name == "Text")
    };
    assert!(words(&page));
    page.admitted(|dom| dom.remove_attribute(details, attr("open")));
    assert!(!words(&page));
}

#[test]
fn a_closed_drop_down_says_what_can_be_chosen() {
    let mut page = page(
        "<select id=l><option id=a>One</option>\
         <optgroup id=g label=More><option id=b>Two</option></optgroup>\
         <option id=c style='display: none'>Three</option><option id=d hidden>Four</option></select>",
    );
    let chosen = |page: &Host| ["a", "b"].map(|id| page.read(id).state.selected);
    assert_eq!(chosen(&page), [Some(true), Some(false)]);
    assert_eq!([name(&page, "a"), name(&page, "b")], ["One", "Two"]);
    assert_eq!([name(&page, "g"), name(&page, "l")], ["More", ""]);
    let place = page.read("l").bounds;
    assert!(place.is_some());
    for id in ["a", "b", "g"] {
        assert_eq!(page.read(id).bounds, place, "{id}");
    }
    assert!(["c", "d"].iter().all(|id| page.find(id).is_none()));
    let [list, option] = ["l", "b"].map(|id| by_id(&page.dom, id));
    page.admitted(|dom| {
        dom.set_option_selected(option, true, true);
    });
    assert_eq!(chosen(&page), [Some(false), Some(true)]);
    page.admitted(|dom| dom.set_attribute(list, attr("size"), "3"));
    assert_ne!(page.read("b").bounds, page.read("l").bounds);
    page.admitted(|dom| dom.remove_attribute(list, attr("size")));
    assert_eq!(page.read("b").bounds, page.read("l").bounds);
}

#[test]
fn a_disabled_fieldset_leaves_its_legend_in_use() {
    let mut page = page(
        "<fieldset id=f><legend><input id=a></legend><legend><input id=b></legend>\
         <input id=c></fieldset><select id=list size=3><optgroup id=g disabled>\
         <option id=d>1</option></optgroup><option id=e>2</option></select>",
    );
    let disabled = |page: &Host| ["a", "b", "c", "d", "e"].map(|id| page.read(id).state.disabled);
    assert_eq!(disabled(&page), [false, false, false, true, false]);
    let fieldset = by_id(&page.dom, "f");
    page.admitted(|dom| dom.set_attribute(fieldset, attr("disabled"), ""));
    assert_eq!(disabled(&page), [false, true, true, true, false]);
    page.admitted(|dom| dom.set_attribute(fieldset, attr("aria-disabled"), "true"));
    assert_eq!(disabled(&page), [true, true, true, true, false]);
}

#[test]
fn radio_buttons_of_one_name_and_form_are_a_group() {
    let mut page = page(
        "<input id=a type=radio name=n><p><input id=b type=radio name=n></p>\
         <form><input id=c type=radio name=n></form><input id=d type=radio>\
         <div role=radiogroup><input id=e type=radio><input id=f type=radio></div>",
    );
    let place = |page: &Host, id: &str| {
        let set = page.read(id).set;
        let size = match set.size {
            Some(Count::Known(size)) => size,
            _ => 0,
        };
        (set.position.unwrap_or(0), size)
    };
    let places = |page: &Host| ["a", "b", "c", "d", "e", "f"].map(|id| place(page, id));
    assert_eq!(
        places(&page),
        [(1, 2), (2, 2), (1, 1), (0, 0), (1, 2), (2, 2)]
    );
    let [a, c] = ["a", "c"].map(|id| by_id(&page.dom, id));
    page.admitted(|dom| dom.set_attribute(c, attr("form"), ""));
    page.admitted(|dom| dom.set_attribute(a, attr("name"), "other"));
    assert_eq!(place(&page, "a"), (1, 1));
    let last = by_id(&page.dom, "b");
    page.admitted(|dom| dom.set_attribute(last, attr("aria-posinset"), "7"));
    assert_eq!(place(&page, "b").0, 7);
}

#[test]
fn a_list_item_needs_its_list() {
    let page = page(
        "<ul><li id=a>A</li><div><li id=b>B</li></div></ul><li id=c>C</li>\
         <ul role=none><li id=d>D</li></ul><div role=list><li id=e>E</li></div>",
    );
    let roles = ["a", "b", "c", "d", "e"].map(|id| page.read(id).role);
    let (item, words) = (Role::ListItem, Role::Label);
    assert_eq!(roles, [item, item, words, words, item]);
}

#[test]
fn a_field_with_a_list_is_a_combo_box() {
    let page = page(
        "<input id=t list=l value=Ber><datalist id=l><option>Berlin</option></datalist>\
         <input id=n type=number list=l>",
    );
    let field = page.read("t");
    assert_eq!(field.role, Role::ComboBox);
    assert_eq!(field.value.as_deref(), Some("Ber"));
    assert_eq!(field.state.autocomplete, Some(Complete::List));
    assert_eq!(field.state.expanded, Some(false));
    assert_eq!(field.relations.controls, [page.id("l")]);
    assert_eq!(page.read("n").role, Role::SpinButton);
}

#[test]
fn marks_in_a_line_dont_break_it() {
    let page = page(
        "<div id=a>One <em>very</em> <strong>long</strong><br>line of H<sub>2</sub>O</div>\
         <div id=b>Saved <img alt='' src=x> today</div>\
         <p><em id=c>Alone</em></p><p id=d>With <mark id=e>marks</mark></p>\
         <div id=f>Go <img id=g alt=home src=x></div>",
    );
    assert_eq!(page.read("a").role, Role::Label);
    assert_eq!(name(&page, "a"), "One very long line of H2O");
    assert_eq!(
        (page.read("b").role, name(&page, "b")),
        (Role::Label, "Saved today")
    );
    assert_eq!(
        (page.read("c").role, name(&page, "c")),
        (Role::Emphasis, "Alone")
    );
    assert_eq!(
        (page.read("d").role, name(&page, "d")),
        (Role::Paragraph, "With marks")
    );
    assert_eq!(page.read("e").role, Role::Unknown);
    assert_eq!(
        (page.read("f").role, page.read("g").role),
        (Role::Unknown, Role::Image)
    );
}

#[test]
fn a_label_names_its_control_whatever_else_is_in_it() {
    let mut page = page(
        "<label id=l>Name <input id=a></label><label for=b id=m>Town</label><input id=b title=Tip>\
         <input id=c placeholder=Street><input id=e title=Zip placeholder=Code>",
    );
    assert_eq!(
        ["a", "b", "c", "e"].map(|id| name(&page, id)),
        ["Name", "Town", "Street", "Zip"]
    );
    assert_eq!(
        (page.read("l").role, page.read("m").role),
        (Role::Unknown, Role::Label)
    );
    assert_eq!(page.read("b").description.as_deref(), Some("Tip"));
    let label = by_id(&page.dom, "m");
    let update = page.admitted(|dom| dom.set_inner_html(label, "<b>City</b>"));
    assert_eq!(name(&page, "b"), "City");
    assert_eq!(changed(&page, &update, &["a", "b", "c", "e", "l"]), ["b"]);
}

#[test]
fn what_leaves_its_label_takes_the_name_from_whoever_refers_to_it() {
    let mut page = page(
        "<label>Town <input id=a type=checkbox></label><p id=p></p>\
         <div role=button id=t aria-labelledby=a></div>",
    );
    assert_eq!((name(&page, "a"), name(&page, "t")), ("Town", "Town"));
    let [control, place] = ["a", "p"].map(|id| by_id(&page.dom, id));
    page.admitted(|dom| dom.append_child(place, control));
    assert_eq!((name(&page, "a"), name(&page, "t")), ("", ""));
}

#[test]
fn what_is_inert_is_there_for_nobody() {
    let mut page = page("<div id=t><button id=b>Go</button>Words</div><button id=o>Out</button>");
    let part = by_id(&page.dom, "t");
    page.admitted(|dom| dom.set_attribute(part, attr("inert"), ""));
    assert!(["t", "b"].iter().all(|id| page.find(id).is_none()));
    assert!(page.find("o").is_some());
    page.admitted(|dom| dom.remove_attribute(part, attr("inert")));
    assert_eq!(name(&page, "b"), "Go");
}

#[test]
fn nobody_offers_to_press_an_option_that_cant_be_chosen_yet() {
    let page = page("<select size=2 id=l><option id=t>1</option></select>");
    assert_eq!(page.read("l").role, Role::ListBox);
    assert!(!page.read("t").actions.contains(&Action::Click));
}
