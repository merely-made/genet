#![cfg_attr(target_arch = "wasm32", allow(unused_crate_dependencies))]

use genet_scripted_dom::{NodeId, ScriptedDom};
use script_engine_api::ScriptEngine;

mod capture;
mod document;
mod host;
#[cfg(feature = "livery")]
mod livery;
mod resource_bridge;
mod script_fetch;

#[cfg(feature = "livery")]
pub use document::{LiveryScriptedDocument, ScriptedValidationNotice};
pub use document::{ScriptedDocument, ScriptedEngine, ScrollKey};
pub use host::ScriptedDocumentOptions;
#[cfg(feature = "livery")]
pub use livery::{LiveryCssom, ScriptedClick};
pub use resource_bridge::{ScriptResourceBridge, ScriptWake, ScriptWakeEvent};
pub use script_runtime_api::{ValidationMessageCatalog, ValidationMessageKind};

pub use genet_host_api::ResourceFetcher;

pub const STRUCTURAL_SHEET: &[&str] = &[
    "html, body, div, p, h1, h2, h3, h4, h5, h6, ul, ol, li, dl, dt, dd, \
     section, article, header, footer, nav, main, aside, figure, figcaption, \
     blockquote, pre, table, thead, tbody, tr, hr, form, fieldset { display: block; }",
    "head, style, script, title, meta, link, base { display: none; }",
    "body { padding: 8px; }",
];

pub fn resolve_href(base: &str, href: &str) -> String {
    if is_windows_drive(href) || href.starts_with('\\') || has_scheme(href) {
        return href.to_string();
    }
    if has_scheme(base) && !is_windows_drive(base) {
        if let Ok(joined) = url::Url::parse(base).and_then(|b| b.join(href)) {
            return joined.to_string();
        }
    }
    resolve_pathlike(base, href)
}

pub(crate) fn document_url(address: &str) -> String {
    #[cfg(any(unix, windows))]
    if is_windows_drive(address) || !has_scheme(address) {
        let end = address.find(['?', '#']).unwrap_or(address.len());
        let (path, rest) = address.split_at(end);
        let file = std::path::absolute(path)
            .ok()
            .and_then(|path| url::Url::from_file_path(path).ok());
        if let Some(file) = file {
            return format!("{file}{rest}");
        }
    }
    address.to_owned()
}

fn is_windows_drive(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn resolve_pathlike(base: &str, href: &str) -> String {
    let base_no_frag = base.split('#').next().unwrap_or("");
    if href.is_empty() {
        return base_no_frag.to_string();
    }
    if href.starts_with('#') {
        return format!("{base_no_frag}{href}");
    }
    let base_path = base_no_frag.split('?').next().unwrap_or("");
    if href.starts_with('?') {
        return format!("{base_path}{href}");
    }
    let (href_path, href_rest) = match href.find(['?', '#']) {
        Some(i) => (&href[..i], &href[i..]),
        None => (href, ""),
    };
    let joined = if href_path.starts_with('/') {
        href_path.to_string()
    } else {
        let cut = base_path.rfind(['/', '\\']).map_or(0, |i| i + 1);
        format!("{}{}", &base_path[..cut], href_path)
    };
    format!("{}{href_rest}", remove_dot_segments(&joined))
}

fn remove_dot_segments(path: &str) -> String {
    if !path.contains("./") && !path.ends_with('.') {
        return path.to_string();
    }
    let leading = path.starts_with('/');
    let trailing = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    let mut out: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "." => {},
            ".." => {
                if out.len() > usize::from(leading) {
                    out.pop();
                }
            },
            other => out.push(other),
        }
    }
    let mut joined = out.join("/");
    if trailing && !joined.ends_with('/') {
        joined.push('/');
    }
    joined
}
fn has_scheme(url: &str) -> bool {
    match url.find(':') {
        Some(i) if i > 0 => url[..i]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')),
        _ => false,
    }
}

pub use genet_scripted_dom::Pins as ReflectorPins;

pub fn pump_and_retire<E: ScriptEngine>(engine: &mut E, pins: &mut ReflectorPins) -> usize {
    engine.pump_microtasks();
    let dead = engine.drain_dead_reflectors();
    pins.retire_dead(dead.into_iter().map(|data| NodeId::from_raw(data)))
}

pub fn collect_dom(dom: &mut ScriptedDom, pins: &ReflectorPins) -> usize {
    dom.collect(pins.iter())
}

pub fn pump_retire_collect<E: ScriptEngine>(
    engine: &mut E,
    pins: &mut ReflectorPins,
    dom: &mut ScriptedDom,
) -> (usize, usize) {
    let unpinned = pump_and_retire(engine, pins);
    let collected = collect_dom(dom, pins);
    (unpinned, collected)
}

#[cfg(all(test, genet_vano, target_pointer_width = "64"))]
mod native {
    use std::cell::RefCell;
    use std::rc::Rc;

    use genet_scripted_dom::{NodeId, ScriptedDom};
    use layout_dom_api::LayoutDomMut;
    use script_engine_api::{CallCx, NativeFn, ScriptEngine, ScriptEngineLive};
    use script_engine_nova::NovaEngine;

    type HostDom = RefCell<ScriptedDom>;

    struct SetText;

    impl NativeFn<NovaEngine> for SetText {
        fn call(
            cx: &mut <NovaEngine as ScriptEngine>::CallCx<'_>,
        ) -> Result<<NovaEngine as ScriptEngine>::Value, <NovaEngine as ScriptEngine>::Error>
        {
            let node = cx.arg(0);
            let text = cx.arg(1);
            let Some(id) = cx.reflector_data(&node) else {
                return Ok(cx.undefined());
            };
            let text = cx.value_to_string(&text)?;
            if let Some(data) = cx.host_data() {
                if let Some(dom) = data.downcast_ref::<HostDom>() {
                    dom.borrow_mut().set_text(NodeId::from_raw(id), &text);
                }
            }
            Ok(cx.undefined())
        }
    }

    pub fn run_script(dom: Rc<RefCell<ScriptedDom>>, reflect: NodeId, source: &str) {
        let mut engine = NovaEngine::new().expect("NovaEngine");
        engine.set_host_data(dom);
        engine
            .set_function::<SetText>("setText", 2)
            .expect("install setText");

        let reflector = engine
            .make_reflector(reflect.raw() as u64)
            .expect("reflector");
        engine.set_global("node", &reflector).expect("install node");

        let _ = engine.eval(source);
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use layout_dom_api::{DomMutation, LayoutDom, LocalName, Namespace, QualName};

        #[test]
        fn js_mutates_dom_through_reflector() {
            let dom = Rc::new(RefCell::new(ScriptedDom::new()));
            let div = {
                let mut d = dom.borrow_mut();
                let root = d.document();
                let div = d.create_element(QualName::new(
                    None,
                    Namespace::from(""),
                    LocalName::from("div"),
                ));
                d.append_child(root, div);
                let mut drained = Vec::new();
                d.drain_mutations(&mut drained);
                div
            };

            run_script(dom.clone(), div, "setText(node, 'hello from JS')");

            let mut d = dom.borrow_mut();
            assert_eq!(d.text(div), Some("hello from JS"));
            let mut muts = Vec::new();
            d.drain_mutations(&mut muts);
            assert!(matches!(
                muts.as_slice(),
                [DomMutation::CharacterDataChanged { .. }]
            ));
        }
    }
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    #[test]
    fn collect_dom_uses_pins_as_roots() {
        use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};
        let qual = |s: &str| QualName::new(None, Namespace::from(""), LocalName::from(s));

        let mut dom = ScriptedDom::new();
        let root = dom.document();
        let orphan = dom.create_element(qual("o"));
        dom.append_child(root, orphan);
        dom.remove_child(orphan);

        let mut pins = ReflectorPins::new();
        pins.pin(orphan);
        assert_eq!(collect_dom(&mut dom, &pins), 0);
        assert!(dom.is_live(orphan));

        pins.unpin(orphan);
        assert_eq!(collect_dom(&mut dom, &pins), 1);
        assert!(!dom.is_live(orphan));
    }
}

#[cfg(all(test, genet_vano, target_pointer_width = "64"))]
mod drain_tests {
    use super::*;
    use script_engine_api::ScriptEngineLive;
    use script_engine_nova::NovaEngine;

    #[test]
    fn non_canonical_reflector_pin_survives_until_teardown() {
        let mut engine = NovaEngine::new().unwrap();
        let mut pins = ReflectorPins::new();

        let reflector = engine.make_reflector(0x42).unwrap();
        pins.pin(NodeId::from_raw(0x42));
        drop(reflector);

        let unpinned = pump_and_retire(&mut engine, &mut pins);
        assert_eq!(unpinned, 0);
        assert!(pins.is_pinned(NodeId::from_raw(0x42)));

        pins.clear();
        assert!(pins.is_empty());
    }
}

#[cfg(test)]
mod href_tests {
    use super::resolve_href;

    #[test]
    fn single_dot_is_collapsed() {
        assert_eq!(
            resolve_href("http://x/main.js", "./dep.js"),
            "http://x/dep.js"
        );
        assert_eq!(
            resolve_href("http://x/a/b/main.js", "./dep.js"),
            "http://x/a/b/dep.js"
        );
        assert_eq!(resolve_href("a/b/main.js", "./dep.js"), "a/b/dep.js");
    }

    #[test]
    fn double_dot_walks_up() {
        assert_eq!(
            resolve_href("http://x/a/b/main.js", "../dep.js"),
            "http://x/a/dep.js"
        );
        assert_eq!(
            resolve_href("http://x/a/b/main.js", "../../dep.js"),
            "http://x/dep.js"
        );
        assert_eq!(
            resolve_href("http://x/a/main.js", "../../../dep.js"),
            "http://x/dep.js"
        );
        assert_eq!(resolve_href("a/b/main.js", "../dep.js"), "a/dep.js");
    }

    #[test]
    fn empty_specifier_is_the_base_without_its_fragment() {
        assert_eq!(resolve_href("http://x/a/main.js", ""), "http://x/a/main.js");
        assert_eq!(
            resolve_href("http://x/a/main.js?v=1#top", ""),
            "http://x/a/main.js?v=1"
        );
        assert_eq!(resolve_href("a/main.js#top", ""), "a/main.js");
    }

    #[test]
    fn fragment_only_keeps_the_path_and_query() {
        assert_eq!(
            resolve_href("http://x/a/main.js?v=1#old", "#new"),
            "http://x/a/main.js?v=1#new"
        );
        assert_eq!(
            resolve_href("a/main.js?v=1#old", "#new"),
            "a/main.js?v=1#new"
        );
    }

    #[test]
    fn query_only_replaces_the_query_and_drops_the_fragment() {
        assert_eq!(
            resolve_href("http://x/a/main.js?v=1#top", "?v=2"),
            "http://x/a/main.js?v=2"
        );
        assert_eq!(resolve_href("a/main.js?v=1#top", "?v=2"), "a/main.js?v=2");
    }

    #[test]
    fn absolute_and_opaque_references_are_unchanged_relative_forms() {
        assert_eq!(
            resolve_href("http://x/a/main.js", "/dep.js"),
            "http://x/dep.js"
        );
        assert_eq!(resolve_href("a/b/main.js", "/dep.js"), "/dep.js");
        assert_eq!(
            resolve_href("http://x/main.js", "https://y/dep.js"),
            "https://y/dep.js"
        );
        assert_eq!(
            resolve_href("http://x/main.js", "data:text/javascript,0"),
            "data:text/javascript,0"
        );
    }

    #[test]
    fn a_windows_drive_is_not_a_scheme() {
        assert_eq!(
            resolve_href("docs/a.html", "C:\\pages\\root.html"),
            "C:\\pages\\root.html"
        );
        assert_eq!(
            resolve_href("C:\\pages\\index.html", "dep.js"),
            "C:\\pages\\dep.js"
        );
    }

    #[test]
    fn ordinary_relative_joins_are_unchanged() {
        assert_eq!(resolve_href("docs/a.html", "b.html"), "docs/b.html");
        assert_eq!(resolve_href("a.html", "sub/c.html"), "sub/c.html");
        assert_eq!(
            resolve_href("file:///x/a.html", "b.html"),
            "file:///x/b.html"
        );
        assert_eq!(
            resolve_href("http://x/index.html", "main.js"),
            "http://x/main.js"
        );
    }
}
