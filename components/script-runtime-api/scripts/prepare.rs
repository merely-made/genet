use layout_dom_api::{LayoutDom, LocalName, Namespace};
use script_engine_api::ScriptEngine;

use super::{Slot, execute};
use crate::modules::{Credentials, FetchOptions, Loader};
use crate::parse::ScriptKind;
use crate::{HostState, NodeId, policy};

struct Facts {
    kind: Option<ScriptKind>,
    src: Option<String>,
    text: String,
    integrity: Option<String>,
    options: FetchOptions,
}

fn facts(host: &HostState, node: NodeId) -> Facts {
    let dom = &host.dom;
    let namespace = Namespace::from("");
    let attribute = |name: &str| dom.attribute(node, &namespace, &LocalName::from(name));
    let credentials = match attribute("crossorigin") {
        Some(value) if value.eq_ignore_ascii_case("use-credentials") => Credentials::Include,
        _ => Credentials::SameOrigin,
    };
    Facts {
        kind: crate::parse::classify(attribute("type"), attribute("language")),
        src: attribute("src").map(str::to_owned),
        text: dom
            .dom_children(node)
            .filter_map(|child| dom.text(child))
            .collect(),
        integrity: attribute("integrity").map(str::to_owned),
        options: FetchOptions {
            credentials,
            referrer_policy: attribute("referrerpolicy")
                .and_then(policy::parse_attribute)
                .unwrap_or_default()
                .to_owned(),
        },
    }
}

pub(super) fn prepare<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    node: NodeId,
    slot: Slot,
) -> bool {
    let facts = facts(&loader.page.host.borrow(), node);
    let url = match (&facts.kind, &facts.src) {
        (Some(ScriptKind::Module), Some(src)) if !src.is_empty() => {
            loader.page.base_url().join(src).ok()
        },
        _ => None,
    };
    match (facts.kind, facts.src, url) {
        (Some(ScriptKind::ImportMap), None, _) => {
            execute::run_map(loader, &facts.text);
            false
        },
        (Some(ScriptKind::Module), None, _) => {
            loader.page.host.borrow_mut().scripts.add(node, false, slot);
            loader.load_inline(node, &facts.text, facts.options);
            true
        },
        (Some(ScriptKind::Module), Some(_), Some(url)) => {
            loader.page.host.borrow_mut().scripts.add(node, true, slot);
            let integrity = match facts.integrity {
                Some(integrity) => integrity,
                None => loader.page.modules().integrity(&url).to_owned(),
            };
            loader.load_external(node, url, facts.options, integrity);
            true
        },
        (Some(ScriptKind::Module | ScriptKind::ImportMap), Some(_), _) => {
            let _ = loader.hook("__queueScriptError", &[&node.raw().to_string()]);
            false
        },
        _ => false,
    }
}
