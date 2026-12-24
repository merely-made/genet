//! The web platform's own tests of roles and names, as far as they are written down in the page.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use document_session_api::DocumentA11yRole as Role;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut};

use super::attributes::{attr, flat, tag};
use super::test_host::Host;

fn folder(name: &str) -> PathBuf {
    let tests = genet_web_tests::tests_root().unwrap_or_else(|error| panic!("{error}"));
    tests.join(name)
}

/// What isn't as the tests want it, and why: all tests with these words in their file or name.
const NOT_YET: &[(&str, &str)] = &[
    (
        "orphan",
        "ruled out: a role isn't checked against what is around it",
    ),
    ("] nesting ", "the test says itself that nobody knows yet"),
    (
        "el-cite-draggable-attr",
        "it asks for a role of one browser",
    ),
    (
        "text-transform:uppercase",
        "scripts look for the words as the page has them",
    ),
    ("text-transform:lowercase", "the same"),
    ("text-transform:capitalize", "the same"),
    (
        "alt counter",
        "Livery reads no alternative text for generated content yet",
    ),
    ("alt_counter_multi_instance", "the same"),
    ("from fallback content", "the same"),
    (
        "::marker",
        "nobody hands the names what stands before a list item yet",
    ),
    ("::after in rtl", "Livery has no `:dir()` yet"),
];

fn elements(dom: &ScriptedDom) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut pending = vec![dom.document()];
    while let Some(node) = pending.pop() {
        found.push(node);
        pending.extend(dom.dom_children(node).collect::<Vec<_>>().into_iter().rev());
    }
    found
}

fn text_of(dom: &ScriptedDom, name: &str) -> String {
    let named = elements(dom);
    let named = named
        .into_iter()
        .filter(|node| tag(dom, *node) == Some(name));
    named
        .map(|node| super::descendant_text(dom, node))
        .collect()
}

fn token(role: Role) -> &'static str {
    match role {
        // Words that are read by themselves, a role that ARIA doesn't have.
        Role::Label => "",
        Role::Image => "image",
        role => role.aria_token().unwrap_or_default(),
    }
}

/// What is wrong with the marked elements of a page, each with the name of its test.
fn faults(path: &Path) -> Vec<(String, String)> {
    let html = std::fs::read_to_string(path).expect("a test page");
    let mut dom = ScriptedDom::from_serialized_document(&html);
    let css = text_of(&dom, "style");
    dom.drain_mutations(&mut Vec::new());
    let host = Host::styled(dom, &[&css]);
    let mut faults = Vec::new();
    for node in elements(&host.dom) {
        let said = |name| attr(&host.dom, node, name);
        let class = said("class").unwrap_or_default();
        let mut classes = class.split_ascii_whitespace();
        let Some(class) = classes.find(|class| *class == "ex" || class.starts_with("ex-")) else {
            continue;
        };
        let read = host.session.node(super::neutral_node_id(&host.dom, node));
        let role = read.map_or("", |read| token(read.role));
        let name = read.and_then(|read| read.name.as_deref());
        let name = flat(name.unwrap_or_default());
        let wanted = match class {
            "ex-generic" => Some(""),
            "ex-label" | "ex-todo" => None,
            _ => said("data-expectedrole").map(|role| if role == "generic" { "" } else { role }),
        };
        let label = said("data-expectedlabel").filter(|_| !matches!(class, "ex-role" | "ex-todo"));
        let mut wrong = Vec::new();
        if let Some(wanted) = wanted.filter(|wanted| *wanted != role) {
            wrong.push(format!("role {role:?}, not {wanted:?}"));
        }
        if let Some(label) = label.filter(|label| *label != name) {
            wrong.push(format!("name {name:?}, not {label:?}"));
        }
        if !wrong.is_empty() {
            let test = said("data-testname").or(wanted).or(label);
            faults.push((test.unwrap_or_default().to_owned(), wrong.join("; ")));
        }
    }
    faults
}

#[test]
fn roles_and_names_are_what_the_web_platform_expects() {
    let mut open: BTreeSet<_> = NOT_YET.iter().map(|(words, _)| *words).collect();
    let mut new = Vec::new();
    for folder in ["html-aam", "wai-aria/role", "accname/name"] {
        let mut pages: Vec<_> = std::fs::read_dir(self::folder(folder))
            .expect("the folder of tests")
            .map(|page| page.expect("a test page").path())
            .filter(|page| page.extension().is_some_and(|kind| kind == "html"))
            .collect();
        pages.sort();
        for page in pages {
            let file = page.file_stem().expect("a name").to_string_lossy();
            for (test, fault) in faults(&page) {
                let test = format!("{file}: {test}");
                match NOT_YET.iter().find(|(words, _)| test.contains(words)) {
                    Some((words, _)) => {
                        open.remove(words);
                    },
                    None => new.push(format!("{test}: {fault}")),
                }
            }
        }
    }
    assert!(new.is_empty(), "{} faults\n{}", new.len(), new.join("\n"));
    assert!(open.is_empty(), "these are right now: {open:?}");
}

/// The roles that a script in `roles.html` goes through one by one.
#[test]
fn each_plain_role_is_published_as_what_it_is() {
    let path = folder("wai-aria/role/roles.html");
    let html = std::fs::read_to_string(path).expect("a test page");
    let list = html.split("let ariaRoles = [").nth(1).expect("the list");
    let list = list.split("];").next().expect("its end");
    let lines = list.lines().map(str::trim);
    let roles: Vec<_> = lines
        .filter_map(|line| line.strip_prefix('"')?.split('"').next())
        .collect();
    assert!(roles.len() > 40, "{roles:?}");
    for role in roles {
        let mut dom = ScriptedDom::new();
        let root = dom.document();
        dom.set_inner_html(root, &format!("<div role=\"{role}\">x</div>"));
        let host = Host::styled(dom, &[]);
        let div = host.dom.dom_children(root).next().expect("the element");
        let read = host.session.node(super::neutral_node_id(&host.dom, div));
        let wanted = match role.to_ascii_lowercase().as_str() {
            "generic" => String::new(),
            role => role.to_owned(),
        };
        assert_eq!(token(read.expect("published").role), wanted, "{role}");
    }
}
