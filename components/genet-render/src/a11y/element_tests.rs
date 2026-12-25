use document_session_api::{
    DocumentA11yAction as Action, DocumentA11yAutoComplete as Complete,
    DocumentA11yCurrent as Current, DocumentA11yHasPopup as Popup, DocumentA11yInvalid as Invalid,
    DocumentA11yLive as Live, DocumentA11yNode, DocumentA11yOrientation as Orientation,
    DocumentA11yRole as Role, DocumentA11yState as State, DocumentA11yToggled as Toggled,
};
use layout_dom_api::LayoutDomMut;

use super::table_fixture::{attr, by_id};
use super::test_page::page;

type Check = fn(&DocumentA11yNode) -> bool;

/// Reads one element for each row, all on one page.
fn check(rows: &[(&str, Check)]) {
    let body: String = rows
        .iter()
        .zip(0..)
        .map(|((attributes, _), at)| format!("<div id=t{at} {attributes}>x</div>"))
        .collect();
    let page = page(&body);
    for ((attributes, holds), at) in rows.iter().zip(0..) {
        let node = page.read(&format!("t{at}"));
        assert!(holds(node), "{attributes}: {node:#?}");
    }
}

fn check_states(rows: &[(&str, fn(&State) -> bool)]) {
    let body: String = rows
        .iter()
        .zip(0..)
        .map(|((attributes, _), at)| format!("<div id=t{at} {attributes}>x</div>"))
        .collect();
    let page = page(&body);
    for ((attributes, holds), at) in rows.iter().zip(0..) {
        let state = page.read(&format!("t{at}")).state;
        assert!(holds(&state), "{attributes}: {state:#?}");
    }
}

#[test]
fn a_role_says_how_it_is_announced_unless_its_author_does() {
    check_states(&[
        ("role=alert", |s| {
            s.live == Some(Live::Assertive) && s.atomic
        }),
        ("role=status", |s| s.live == Some(Live::Polite) && s.atomic),
        ("role=log", |s| s.live == Some(Live::Polite) && !s.atomic),
        ("role=timer", |s| s.live == Some(Live::Off) && !s.atomic),
        ("role=marquee", |s| s.live == Some(Live::Off)),
        ("role=group", |s| s.live.is_none() && !s.atomic),
        ("role=alert aria-live=polite", |s| {
            s.live == Some(Live::Polite) && s.atomic
        }),
        ("role=status aria-atomic=false", |s| !s.atomic),
        ("role=group aria-live=assertive aria-atomic=true", |s| {
            s.live == Some(Live::Assertive) && s.atomic
        }),
        ("role=status aria-live=loudly", |s| {
            s.live == Some(Live::Polite)
        }),
    ]);
}

#[test]
fn a_role_says_how_it_lies_unless_its_author_does() {
    check_states(&[
        ("role=listbox", |s| {
            s.orientation == Some(Orientation::Vertical)
        }),
        ("role=menu", |s| {
            s.orientation == Some(Orientation::Vertical)
        }),
        ("role=scrollbar", |s| {
            s.orientation == Some(Orientation::Vertical)
        }),
        ("role=tree", |s| {
            s.orientation == Some(Orientation::Vertical)
        }),
        ("role=menubar", |s| {
            s.orientation == Some(Orientation::Horizontal)
        }),
        ("role=slider", |s| {
            s.orientation == Some(Orientation::Horizontal)
        }),
        ("role=separator", |s| {
            s.orientation == Some(Orientation::Horizontal)
        }),
        ("role=tablist", |s| {
            s.orientation == Some(Orientation::Horizontal)
        }),
        ("role=toolbar", |s| {
            s.orientation == Some(Orientation::Horizontal)
        }),
        ("role=radiogroup", |s| s.orientation.is_none()),
        ("role=slider aria-orientation=vertical", |s| {
            s.orientation == Some(Orientation::Vertical)
        }),
        ("role=listbox aria-orientation=undefined", |s| {
            s.orientation.is_none()
        }),
    ]);
}

#[test]
fn popups_and_what_they_do_to_their_opener() {
    check_states(&[
        ("role=combobox", |s| {
            s.has_popup == Some(Popup::ListBox) && s.expanded == Some(false)
        }),
        (
            "role=combobox aria-haspopup=dialog aria-expanded=true",
            |s| s.has_popup == Some(Popup::Dialog) && s.expanded == Some(true),
        ),
        ("role=combobox aria-haspopup=false", |s| {
            s.has_popup.is_none()
        }),
        ("role=button aria-haspopup=true", |s| {
            s.has_popup == Some(Popup::Menu) && s.expanded.is_none()
        }),
        ("role=button aria-haspopup=tree", |s| {
            s.has_popup == Some(Popup::Tree)
        }),
        ("role=button aria-haspopup=grid", |s| {
            s.has_popup == Some(Popup::Grid)
        }),
        ("role=button aria-haspopup=window", |s| {
            s.has_popup.is_none()
        }),
        ("role=button", |s| s.has_popup.is_none()),
    ]);
}

#[test]
fn what_can_be_checked_is_checked_or_not() {
    check_states(&[
        ("role=checkbox", |s| {
            s.checked == Some(false) && s.toggled.is_none()
        }),
        ("role=menuitemcheckbox", |s| s.checked == Some(false)),
        ("role=menuitemradio", |s| s.checked == Some(false)),
        ("role=radio", |s| s.checked == Some(false)),
        ("role=switch", |s| s.checked == Some(false)),
        ("role=option", |s| s.checked.is_none()),
        ("role=checkbox aria-checked=true", |s| {
            s.checked == Some(true)
        }),
        ("role=checkbox aria-checked=mixed", |s| {
            s.checked.is_none() && s.toggled == Some(Toggled::Mixed)
        }),
        ("role=menuitemcheckbox aria-checked=mixed", |s| {
            s.toggled == Some(Toggled::Mixed)
        }),
        ("role=radio aria-checked=mixed", |s| {
            s.checked == Some(false) && s.toggled == Some(Toggled::Off)
        }),
        ("role=menuitemradio aria-checked=mixed", |s| {
            s.toggled == Some(Toggled::Off)
        }),
        ("role=switch aria-checked=mixed", |s| {
            s.toggled == Some(Toggled::Off)
        }),
        ("role=option aria-checked=true", |s| s.checked == Some(true)),
        ("role=button aria-pressed=mixed", |s| {
            s.checked.is_none() && s.toggled == Some(Toggled::Mixed)
        }),
    ]);
}

#[test]
fn a_word_that_nobody_knows_says_wrong_or_current() {
    check_states(&[
        ("aria-invalid=true", |s| s.invalid == Some(Invalid::True)),
        ("aria-invalid=grammar", |s| {
            s.invalid == Some(Invalid::Grammar)
        }),
        ("aria-invalid=Spelling", |s| {
            s.invalid == Some(Invalid::Spelling)
        }),
        ("aria-invalid=yes", |s| s.invalid == Some(Invalid::True)),
        ("aria-invalid=false", |s| s.invalid.is_none()),
        ("aria-invalid=''", |s| s.invalid.is_none()),
        ("role=textbox", |s| s.invalid.is_none()),
        ("aria-current=true", |s| s.current == Some(Current::True)),
        ("aria-current=page", |s| s.current == Some(Current::Page)),
        ("aria-current=step", |s| s.current == Some(Current::Step)),
        ("aria-current=location", |s| {
            s.current == Some(Current::Location)
        }),
        ("aria-current=date", |s| s.current == Some(Current::Date)),
        ("aria-current=time", |s| s.current == Some(Current::Time)),
        ("aria-current=here", |s| s.current == Some(Current::True)),
        ("aria-current=false", |s| s.current.is_none()),
    ]);
}

#[test]
fn the_rest_of_the_states() {
    check_states(&[
        ("role=dialog aria-modal=true", |s| s.modal),
        ("role=alertdialog aria-modal=true", |s| s.modal),
        ("role=dialog", |s| !s.modal),
        ("role=group aria-modal=true", |s| !s.modal),
        ("aria-busy=true", |s| s.busy),
        ("role=listbox aria-multiselectable=true", |s| {
            s.multiselectable
        }),
        ("role=listbox", |s| !s.multiselectable),
        ("role=combobox aria-autocomplete=inline", |s| {
            s.autocomplete == Some(Complete::Inline)
        }),
        ("role=combobox aria-autocomplete=list", |s| {
            s.autocomplete == Some(Complete::List)
        }),
        ("role=combobox aria-autocomplete=both", |s| {
            s.autocomplete == Some(Complete::Both)
        }),
        ("role=combobox aria-autocomplete=none", |s| {
            s.autocomplete.is_none()
        }),
        ("role=textbox aria-multiline=true", |s| s.multiline),
        ("role=textbox", |s| !s.multiline),
        ("role=textbox contenteditable", |s| {
            s.multiline && s.editable
        }),
        ("role=textbox contenteditable aria-multiline=false", |s| {
            !s.multiline
        }),
        ("role=textbox contenteditable=false", |s| {
            !s.multiline && !s.editable
        }),
    ]);
}

#[test]
fn being_disabled_reaches_what_can_have_the_focus_inside() {
    let mut page = page(
        "<div role=group aria-disabled=true id=group><div role=button id=button>Go</div>\
         <div tabindex=0 id=stop>Stop</div><div id=words>Words</div></div>\
         <div role=button aria-disabled=true id=whole><span tabindex=0 id=inner>Go</span></div>",
    );
    let disabled = |page: &super::test_host::Host| {
        ["group", "button", "stop", "words", "whole", "inner"]
            .map(|id| page.read(id).state.disabled)
    };
    assert_eq!(disabled(&page), [true, true, true, false, true, false]);
    assert!(page.read("button").actions.is_empty());
    let group = by_id(&page.dom, "group");
    page.changed(|dom| dom.remove_attribute(group, attr("aria-disabled")));
    assert_eq!(disabled(&page), [false, false, false, false, true, false]);
    assert!(page.read("button").actions.contains(&Action::Click));
}

#[test]
fn a_grid_says_whether_its_cells_can_be_changed() {
    let page = page(
        "<div role=grid aria-readonly=true><div role=row><div role=gridcell id=a>1</div>\
         <div role=gridcell aria-readonly=false id=b>2</div><div role=columnheader id=c>3</div>\
         </div></div>\
         <div role=grid><div role=row><div role=gridcell id=d>4</div></div></div>",
    );
    let read_only = ["a", "b", "c", "d"].map(|id| page.read(id).state.read_only);
    assert_eq!(read_only, [true, false, false, false]);
}

#[test]
fn a_range_without_numbers_has_those_of_its_role() {
    fn numbers(node: &DocumentA11yNode) -> [Option<f64>; 3] {
        [
            node.numeric_value,
            node.numeric_minimum,
            node.numeric_maximum,
        ]
    }
    check(&[
        ("role=slider", |n| {
            numbers(n) == [Some(50.0), Some(0.0), Some(100.0)]
        }),
        ("role=slider aria-valuemin=10 aria-valuemax=20", |n| {
            numbers(n) == [Some(15.0), Some(10.0), Some(20.0)]
        }),
        ("role=slider aria-valuenow=-3", |n| {
            n.numeric_value == Some(0.0)
        }),
        ("role=slider aria-valuenow=300", |n| {
            n.numeric_value == Some(100.0)
        }),
        ("role=slider aria-valuenow=soon", |n| {
            n.numeric_value == Some(50.0)
        }),
        ("role=slider aria-valuenow=NaN", |n| {
            n.numeric_value == Some(50.0)
        }),
        ("role=scrollbar aria-valuenow=7", |n| {
            n.numeric_value == Some(7.0)
        }),
        ("role=meter aria-valuemin=5", |n| {
            numbers(n) == [Some(5.0), Some(5.0), Some(100.0)]
        }),
        ("role=progressbar", |n| {
            numbers(n) == [None, Some(0.0), Some(100.0)]
        }),
        ("role=progressbar aria-valuenow=40", |n| {
            n.numeric_value == Some(40.0)
        }),
        ("role=spinbutton aria-valuenow=5", |n| {
            numbers(n) == [Some(5.0), None, None]
        }),
        ("role=separator", |n| numbers(n) == [None, None, None]),
        ("role=separator tabindex=0", |n| {
            numbers(n) == [Some(50.0), Some(0.0), Some(100.0)]
        }),
    ]);
}

#[test]
fn a_range_says_its_value_in_words() {
    check(&[
        ("role=slider aria-valuetext='30 percent'", |n| {
            n.value.as_deref() == Some("30 percent")
        }),
        ("role=progressbar aria-valuetext='Step 2'", |n| {
            n.value.as_deref() == Some("Step 2")
        }),
        ("role=meter aria-valuetext=Low", |n| {
            n.value.as_deref() == Some("Low")
        }),
        ("role=separator tabindex=0 aria-valuetext=35%", |n| {
            n.value.as_deref() == Some("35%")
        }),
        ("role=slider aria-valuetext=' '", |n| n.value.is_none()),
        ("role=group aria-valuetext=Words", |n| n.value.is_none()),
        ("role=combobox", |n| n.value.as_deref() == Some("x")),
    ]);
}

#[test]
fn what_an_author_says_in_words_is_read_as_words() {
    check(&[
        ("role=textbox aria-placeholder=' A  name '", |n| {
            n.placeholder.as_deref() == Some("A name")
        }),
        ("role=group aria-roledescription=slide", |n| {
            n.role_description.as_deref() == Some("slide")
        }),
        ("role=group aria-roledescription=''", |n| {
            n.role_description.is_none()
        }),
        ("role=button aria-keyshortcuts='Control+O Meta+O'", |n| {
            n.key_shortcuts.as_deref() == Some("Control+O Meta+O")
        }),
        ("lang=fr", |n| n.language.as_deref() == Some("fr")),
        ("role=group", |n| {
            n.language.is_none() && n.key_shortcuts.is_none() && n.placeholder.is_none()
        }),
    ]);
    let page = page("<input id=a placeholder=Find aria-placeholder=Other><div lang=de id=b></div>");
    assert_eq!(page.read("a").placeholder.as_deref(), Some("Find"));
    assert_eq!(page.read("a").role, Role::TextField);
}

#[test]
fn what_a_press_does_something_to_says_so() {
    fn can(node: &DocumentA11yNode, action: Action) -> bool {
        node.actions.contains(&action)
    }
    check(&[
        ("role=option", |n| {
            can(n, Action::Click) && !can(n, Action::Focus)
        }),
        ("role=treeitem", |n| can(n, Action::Click)),
        ("role=menuitem", |n| {
            can(n, Action::Click) && !can(n, Action::Focus)
        }),
        ("role=menuitem tabindex=-1", |n| can(n, Action::Focus)),
        ("role=slider tabindex=0", |n| {
            can(n, Action::Focus) && !can(n, Action::Click)
        }),
        ("role=option aria-disabled=true", |n| n.actions.is_empty()),
        ("role=row", |n| n.actions.is_empty()),
        ("role=row tabindex=-1", |n| {
            can(n, Action::Click) && can(n, Action::Focus)
        }),
        ("role=gridcell", |n| n.actions.is_empty()),
        ("role=gridcell tabindex=-1", |n| can(n, Action::Click)),
        ("role=columnheader tabindex=0", |n| can(n, Action::Click)),
        ("role=rowheader tabindex=0", |n| can(n, Action::Click)),
        ("role=separator tabindex=0", |n| {
            can(n, Action::Focus) && !can(n, Action::Click)
        }),
        ("role=group", |n| n.actions.is_empty()),
    ]);
}

#[test]
fn the_platforms_get_it_too() {
    let page = page(
        "<div role=alert id=alert>Saved</div>\
         <div role=slider aria-valuetext='30 percent' aria-valuenow=30 id=slider></div>\
         <div role=dialog aria-modal=true aria-label=Settings id=dialog></div>\
         <div role=textbox aria-invalid=true aria-placeholder=Name aria-label=Name id=field></div>\
         <div role=button lang=fr aria-keyshortcuts=Control+O aria-current=page id=go>Ouvrir</div>",
    );
    let alert = page.native("alert");
    assert_eq!(alert.live(), Some(accesskit::Live::Assertive));
    assert!(alert.is_live_atomic());
    let slider = page.native("slider");
    assert_eq!(slider.value(), Some("30 percent"));
    assert_eq!(slider.numeric_value(), Some(30.0));
    assert!(page.native("dialog").is_modal());
    let field = page.native("field");
    assert_eq!(field.invalid(), Some(accesskit::Invalid::True));
    assert_eq!(field.placeholder(), Some("Name"));
    let go = page.native("go");
    assert_eq!(go.language(), Some("fr"));
    assert_eq!(go.keyboard_shortcut(), Some("Control+O"));
    assert_eq!(go.aria_current(), Some(accesskit::AriaCurrent::Page));
}
