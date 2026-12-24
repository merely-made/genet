use document_session_api::DocumentA11yRole;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

/// Whether a role says something here. `none` doesn't.
pub(super) fn modelled(token: &str) -> bool {
    DocumentA11yRole::from_aria(token).is_some()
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
    first_role_token(dom.attribute(node, &Namespace::default(), &LocalName::from("role"))?)
}

pub(super) fn document_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> DocumentA11yRole {
    if let Some(role) = explicit_role(dom, node)
        .as_deref()
        .and_then(DocumentA11yRole::from_aria)
    {
        return role;
    }
    if dom.element_name(node).is_some_and(|name| {
        name.ns.as_str() == "http://www.w3.org/1999/xhtml"
            && name.local.as_str().eq_ignore_ascii_case("input")
    }) {
        let input_type = dom
            .attribute(node, &Namespace::default(), &LocalName::from("type"))
            .map(str::to_ascii_lowercase)
            .unwrap_or_else(|| "text".to_owned());
        match input_type.as_str() {
            "checkbox" => return DocumentA11yRole::CheckBox,
            "radio" => return DocumentA11yRole::RadioButton,
            _ => {},
        }
    }
    match dom.kind(node) {
        NodeKind::Document => DocumentA11yRole::Window,
        NodeKind::Element => match dom.element_name(node).map(|name| name.local.as_str()) {
            Some("html") => DocumentA11yRole::Document,
            Some("article") => DocumentA11yRole::Article,
            Some("nav") => DocumentA11yRole::Navigation,
            Some("main") => DocumentA11yRole::Main,
            Some("form") => DocumentA11yRole::Form,
            Some("dialog") => DocumentA11yRole::Dialog,
            Some("h1") => DocumentA11yRole::Heading { level: 1 },
            Some("h2") => DocumentA11yRole::Heading { level: 2 },
            Some("h3") => DocumentA11yRole::Heading { level: 3 },
            Some("h4") => DocumentA11yRole::Heading { level: 4 },
            Some("h5") => DocumentA11yRole::Heading { level: 5 },
            Some("h6") => DocumentA11yRole::Heading { level: 6 },
            Some("p") => DocumentA11yRole::Paragraph,
            Some("a")
                if dom
                    .attribute(node, &Namespace::default(), &LocalName::from("href"))
                    .is_some() =>
            {
                DocumentA11yRole::Link
            },
            Some("button") => DocumentA11yRole::Button,
            Some("input" | "textarea") => DocumentA11yRole::TextField,
            Some("label") => DocumentA11yRole::Label,
            Some("ul" | "ol") => DocumentA11yRole::List,
            Some("li") => DocumentA11yRole::ListItem,
            Some("table") => DocumentA11yRole::Table,
            Some("tr") => DocumentA11yRole::Row,
            Some("td" | "th") => super::grid::native_cell_role(dom, node),
            Some("img") => DocumentA11yRole::Image,
            _ => DocumentA11yRole::Unknown,
        },
        _ => DocumentA11yRole::Unknown,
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
    fn an_unmodelled_real_role_wins_over_later_tokens() {
        assert_eq!(role_of("<div id=t role=presentation></div>"), Unknown);
        assert_eq!(
            role_of("<div id=t role='presentation button'></div>"),
            Unknown
        );
        assert_eq!(role_of("<div id=t role='none grid'></div>"), Unknown);
        assert_eq!(role_of("<div id=t role='foo button'></div>"), Button);
        assert_eq!(role_of("<div id=t role=subscript></div>"), Unknown);
        assert_eq!(role_of("<div id=t role='subscript grid'></div>"), Unknown);
        assert_eq!(
            role_of("<h3 id=t role='presentation button'>h</h3>"),
            Heading { level: 3 }
        );
        assert_eq!(
            role_of("<button id=t role='Subscript grid'>b</button>"),
            Button
        );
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
