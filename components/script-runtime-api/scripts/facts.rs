use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

use crate::dom::markup_insertion;
use crate::mime::is_javascript;
use crate::modules::{Credentials, FetchOptions};
use crate::{HostState, NodeId, policy};

const HTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ScriptKind {
    Classic,
    Module,
    ImportMap,
}

pub(crate) struct Facts {
    pub(super) kind: ScriptKind,
    pub(super) src: Option<String>,
    pub(super) text: String,
    pub(super) is_async: bool,
    pub(super) is_deferred: bool,
    pub(super) charset: Option<String>,
    pub(super) cross_origin: Option<Credentials>,
    pub(super) integrity: Option<String>,
    pub(super) referrer_policy: String,
}

impl Facts {
    pub(super) fn options(&self) -> FetchOptions {
        FetchOptions {
            credentials: self.cross_origin.unwrap_or_default(),
            referrer_policy: self.referrer_policy.clone(),
        }
    }
}

fn classify(ty: Option<&str>, language: Option<&str>) -> Option<ScriptKind> {
    let stated = match (ty, language) {
        (Some(""), _) | (None, None | Some("")) => return Some(ScriptKind::Classic),
        (Some(ty), _) => ty.to_owned(),
        (None, Some(language)) => format!("text/{language}"),
    };
    let trimmed = ty.map(|ty| ty.trim_matches(|c: char| c.is_ascii_whitespace()));
    if is_javascript(&stated) || trimmed.is_some_and(is_javascript) {
        Some(ScriptKind::Classic)
    } else if stated.eq_ignore_ascii_case("module") {
        Some(ScriptKind::Module)
    } else if stated.eq_ignore_ascii_case("importmap") {
        Some(ScriptKind::ImportMap)
    } else {
        None
    }
}

pub(crate) fn document_of(host: &HostState, node: NodeId) -> Option<NodeId> {
    host.dom
        .tree_root(node)
        .filter(|&root| host.dom.kind(root) == NodeKind::Document)
}

fn runs_on_load(target: &str, event: &str) -> bool {
    let is = |stated: &str, known: &str| {
        stated
            .trim_matches(|c: char| c.is_ascii_whitespace())
            .eq_ignore_ascii_case(known)
    };
    is(target, "window") && (is(event, "onload") || is(event, "onload()"))
}

pub(crate) fn is_script(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.element_name(node).is_some_and(|name| {
        name.local.as_str() == "script" && matches!(name.ns.as_str(), HTML | SVG)
    })
}

pub(crate) fn scripts_in(dom: &ScriptedDom, root: NodeId, with_templates: bool) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut open = vec![root];
    while let Some(node) = open.pop() {
        if is_script(dom, node) {
            found.push(node);
        }
        let first = open.len();
        open.extend(dom.shadow_root_of(node));
        open.extend(dom.template_contents_of(node).filter(|_| with_templates));
        open.extend(dom.dom_children(node));
        open[first..].reverse();
    }
    found
}

fn is_html(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.element_name(node)
        .is_some_and(|name| name.ns.as_str() == HTML)
}

pub(crate) fn source_of(dom: &ScriptedDom, node: NodeId) -> Option<String> {
    let places: &[(&str, &str)] = if is_html(dom, node) {
        &[("", "src")]
    } else {
        &[("", "href"), (XLINK, "href")]
    };
    places.iter().find_map(|(namespace, name)| {
        dom.attribute(node, &Namespace::from(*namespace), &LocalName::from(*name))
            .map(str::to_owned)
    })
}

pub(crate) fn start(host: &mut HostState, node: NodeId, by_parser: bool) -> Option<Facts> {
    if by_parser {
        markup_insertion::clear_parser_inserted(host, node);
    }
    if markup_insertion::script_started(host, node) || !is_script(&host.dom, node) {
        return None;
    }
    let dom = &host.dom;
    let is_html = is_html(dom, node);
    let attribute = |name: &str| {
        dom.attribute(node, &Namespace::from(""), &LocalName::from(name))
            .map(str::to_owned)
    };
    let html_attribute = |name: &str| attribute(name).filter(|_| is_html);
    let has_async = attribute("async").is_some();
    let src = source_of(dom, node);
    let text = dom.child_text_content(node);
    let kind = classify(
        attribute("type").as_deref(),
        html_attribute("language").as_deref(),
    );
    let refused = kind == Some(ScriptKind::Classic)
        && (html_attribute("nomodule").is_some()
            || html_attribute("for")
                .zip(html_attribute("event"))
                .is_some_and(|(target, event)| !runs_on_load(&target, &event)));
    let (charset, integrity) = (html_attribute("charset"), attribute("integrity"));
    let is_deferred = html_attribute("defer").is_some();
    let cross_origin = attribute("crossorigin").map(|value| {
        if value.eq_ignore_ascii_case("use-credentials") {
            Credentials::Include
        } else {
            Credentials::SameOrigin
        }
    });
    let referrer_policy = attribute("referrerpolicy")
        .and_then(|value| policy::parse_attribute(&value))
        .unwrap_or_default()
        .to_owned();
    if by_parser && !has_async {
        host.scripts.in_turn.remove(&node);
    }
    if src.is_none() && text.is_empty() {
        return None;
    }
    let document = document_of(host, node)?;
    let kind = kind?;
    if by_parser {
        host.scripts.in_turn.insert(node);
    }
    host.markup.already_started.insert(node);
    let inert = document != host.dom.document() || host.markup.body_load_scripting_disabled;
    if inert || refused {
        return None;
    }
    Some(Facts {
        kind,
        src,
        text,
        is_async: has_async || !host.scripts.in_turn.contains(&node),
        is_deferred,
        charset,
        cross_origin,
        integrity,
        referrer_policy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_types() {
        for (ty, language, kind) in [
            (None, None, Some(ScriptKind::Classic)),
            (Some(""), None, Some(ScriptKind::Classic)),
            (Some(""), Some("vbscript"), Some(ScriptKind::Classic)),
            (None, Some(""), Some(ScriptKind::Classic)),
            (None, Some("JavaScript"), Some(ScriptKind::Classic)),
            (None, Some("vbscript"), None),
            (Some("Text/JavaScript"), None, Some(ScriptKind::Classic)),
            (Some(" text/javascript\n"), None, Some(ScriptKind::Classic)),
            (Some("text/javascript; charset=utf-8"), None, None),
            (Some("text/plain"), None, None),
            (Some(" "), None, None),
            (Some("application/json"), None, None),
            (Some("module"), None, Some(ScriptKind::Module)),
            (Some("MODULE"), None, Some(ScriptKind::Module)),
            (Some(" module"), None, None),
            (Some("ImportMap"), None, Some(ScriptKind::ImportMap)),
            (Some("importmap "), None, None),
        ] {
            assert_eq!(classify(ty, language), kind, "{ty:?} {language:?}");
        }
    }

    #[test]
    fn scripts_for_an_event() {
        for (target, event, runs) in [
            ("window", "onload", true),
            (" Window ", "\tonLoad() ", true),
            ("window", "load", false),
            ("document", "onload", false),
        ] {
            assert_eq!(runs_on_load(target, event), runs, "{target:?} {event:?}");
        }
    }
}
