use std::borrow::Cow;

use document_session_api::DocumentA11yRole as Role;
use layout_dom_api::LayoutDom;

use super::attributes::attr;
use super::html::{Place, keeps_its_role, least_role, native_role};

/// Whether a role says something here. `none` doesn't.
pub(super) fn modelled(token: &str) -> bool {
    Role::from_aria(token).is_some()
}

pub const ARIA_1_2_ROLES: &[&str] = &[
    "alert",
    "alertdialog",
    "application",
    "article",
    "banner",
    "blockquote",
    "button",
    "caption",
    "cell",
    "checkbox",
    "code",
    "columnheader",
    "combobox",
    "complementary",
    "contentinfo",
    "definition",
    "deletion",
    "dialog",
    "directory",
    "document",
    "emphasis",
    "feed",
    "figure",
    "form",
    "generic",
    "grid",
    "gridcell",
    "group",
    "heading",
    "img",
    "insertion",
    "link",
    "list",
    "listbox",
    "listitem",
    "log",
    "main",
    "marquee",
    "math",
    "menu",
    "menubar",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "meter",
    "navigation",
    "none",
    "note",
    "option",
    "paragraph",
    "presentation",
    "progressbar",
    "radio",
    "radiogroup",
    "region",
    "row",
    "rowgroup",
    "rowheader",
    "scrollbar",
    "search",
    "searchbox",
    "separator",
    "slider",
    "spinbutton",
    "status",
    "strong",
    "subscript",
    "superscript",
    "switch",
    "tab",
    "table",
    "tablist",
    "tabpanel",
    "term",
    "textbox",
    "time",
    "timer",
    "toolbar",
    "tooltip",
    "tree",
    "treegrid",
    "treeitem",
];

const GRAPHICS_ROLES: &[&str] = &["graphics-document", "graphics-object", "graphics-symbol"];

pub fn first_role_token(value: &str) -> Option<String> {
    value
        .split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .find(|token| {
            ARIA_1_2_ROLES.contains(&token.as_str())
                || GRAPHICS_ROLES.contains(&token.as_str())
                || modelled(token)
        })
}

pub(super) fn explicit_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<String> {
    first_role_token(attr(dom, node, "role")?)
}

/// What an element is at most: with a name, and in the place where it means the most.
pub(super) fn document_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> Role {
    let place = Place {
        list: true,
        ..Place::default()
    };
    role_of(dom, node, place, true)
}

/// What an element is. `named` says whether it has a name of its own.
pub(super) fn role_of<D: LayoutDom>(dom: &D, node: D::NodeId, place: Place, named: bool) -> Role {
    let said = attr(dom, node, "role").unwrap_or_default();
    for token in said.split_ascii_whitespace() {
        let token = match token.contains(|c: char| c.is_ascii_uppercase()) {
            true => Cow::Owned(token.to_ascii_lowercase()),
            false => Cow::Borrowed(token),
        };
        match &*token {
            "none" | "presentation" if keeps_its_role(dom, node) => break,
            "none" | "presentation" | "generic" => return least_role(dom, node),
            // Without a name they are no landmarks, and what comes after them counts.
            "form" | "region" if !named => {},
            token => match Role::from_aria(token) {
                Some(role) => return role,
                None if first_role_token(token).is_some() => break,
                None => {},
            },
        }
    }
    match native_role(dom, node, place, named) {
        Role::Unknown => least_role(dom, node),
        role => role,
    }
}

#[cfg(test)]
mod tests {
    use document_session_api::DocumentA11yRole::{self, *};
    use genet_scripted_dom::ScriptedDom;
    use layout_dom_api::{LayoutDom, LayoutDomMut};

    use super::document_role;
    use crate::a11y::table_fixture::by_id;

    fn role_of(html: &str) -> DocumentA11yRole {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        dom.set_inner_html(root, html);
        document_role(&dom, by_id(&dom, "t"))
    }

    #[test]
    fn the_first_recognised_role_token_wins() {
        assert_eq!(role_of("<div id=t role='grid foo'></div>"), Grid);
        assert_eq!(role_of("<div id=t role='foo grid'></div>"), Grid);
        assert_eq!(role_of("<div id=t role='row grid'></div>"), Row);
        assert_eq!(role_of("<div id=t role=' \t GRID \n row '></div>"), Grid);
        assert_eq!(role_of("<div id=t role='TreeGrid'></div>"), TreeGrid);
    }

    #[test]
    fn no_recognised_token_falls_back_to_the_native_role() {
        assert_eq!(role_of("<div id=t role=foo></div>"), Unknown);
        assert_eq!(role_of("<button id=t role='foo bar'>b</button>"), Button);
        assert_eq!(role_of("<button id=t role='  '>b</button>"), Button);
        assert_eq!(role_of("<h2 id=t role=''>h</h2>"), Heading { level: 2 });
    }

    #[test]
    fn a_real_role_wins_over_later_tokens_whether_it_is_modelled_or_not() {
        assert_eq!(role_of("<div id=t role=presentation></div>"), Unknown);
        assert_eq!(
            role_of("<div id=t role='presentation button'></div>"),
            Unknown
        );
        assert_eq!(role_of("<div id=t role='none grid'></div>"), Unknown);
        assert_eq!(role_of("<div id=t role='foo button'></div>"), Button);
        assert_eq!(role_of("<div id=t role=subscript></div>"), Subscript);
        assert_eq!(
            role_of("<h3 id=t role='presentation button'>h</h3>"),
            Unknown
        );
        assert_eq!(
            role_of("<button id=t role='Graphics-symbol grid'>b</button>"),
            Button
        );
    }

    #[test]
    fn an_element_that_says_more_keeps_its_role() {
        let heading = Heading { level: 3 };
        for (more, role) in [
            ("aria-level=2", Unknown),
            ("aria-label='  '", Unknown),
            ("aria-label=h", heading),
            ("aria-describedby=t", heading),
            ("tabindex=-1", heading),
            ("contenteditable", heading),
        ] {
            assert_eq!(role_of(&format!("<h3 id=t role=none {more}>h</h3>")), role);
        }
        assert_eq!(role_of("<button id=t role=none>b</button>"), Button);
        assert_eq!(role_of("<button id=t role=generic>b</button>"), Unknown);
        assert_eq!(role_of("<a id=t role=none>a</a>"), Unknown);
        assert_eq!(role_of("<a id=t href=x role=none>a</a>"), Link);
    }

    #[test]
    fn what_can_be_dragged_shown_or_focused_as_a_whole_is_at_least_a_group() {
        for attribute in ["draggable", "draggable=true", "popover", "autofocus"] {
            assert_eq!(role_of(&format!("<div id=t {attribute}></div>")), Group);
            assert_eq!(role_of(&format!("<p id=t {attribute}></p>")), Paragraph);
            let none = format!("<p id=t role=none {attribute}></p>");
            assert_eq!(role_of(&none), Group);
        }
        assert_eq!(role_of("<div id=t draggable=false></div>"), Unknown);
    }

    #[test]
    fn graphics_roles_win_in_source_order_without_changing_the_core_list() {
        for token in ["graphics-document", "graphics-object", "graphics-symbol"] {
            assert!(!super::ARIA_1_2_ROLES.contains(&token));
            let value = format!("bogus\t{}\nbutton", token.to_ascii_uppercase());
            assert_eq!(super::first_role_token(&value).as_deref(), Some(token));
            assert_eq!(
                super::first_role_token(&format!("grid {token}")).as_deref(),
                Some("grid")
            );
            assert_eq!(
                role_of(&format!("<h2 id=t role='{value}'>h</h2>")),
                Heading { level: 2 }
            );
            assert_eq!(
                role_of(&format!("<div id=t role='{value}'></div>")),
                Unknown
            );
        }
        assert_eq!(
            role_of("<div id=t role='graphics-unknown grid'></div>"),
            Grid
        );
        assert_eq!(super::first_role_token("graphics"), None);
    }

    #[test]
    fn the_role_list_has_every_aria_1_2_role_once() {
        let mut roles = super::ARIA_1_2_ROLES.to_vec();
        roles.sort_unstable();
        roles.dedup();
        assert_eq!(roles.len(), 82);
        assert!(!roles.contains(&"image"), "image is ARIA 1.3");
        assert_eq!(
            super::first_role_token(" FOO\tImage "),
            Some("image".into())
        );
    }
}
