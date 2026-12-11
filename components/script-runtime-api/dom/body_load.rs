// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

use super::*;

const HTML: &str = "http://www.w3.org/1999/xhtml";

fn html_child(dom: &ScriptedDom, parent: NodeId, names: &[&str]) -> Option<NodeId> {
    dom.dom_children(parent).find(|&node| {
        dom.element_name(node)
            .is_some_and(|name| name.ns.as_str() == HTML && names.contains(&name.local.as_str()))
    })
}

pub(super) fn document_body(dom: &ScriptedDom, document: NodeId) -> Option<NodeId> {
    let root = html_child(dom, document, &["html"])?;
    html_child(dom, root, &["body", "frameset"])
}

pub(super) fn parser_value(dom: &ScriptedDom) -> Option<(NodeId, String)> {
    let body = document_body(dom, dom.document())?;
    let value = dom.attribute(body, &Namespace::from(""), &LocalName::from("onload"))?;
    Some((body, value.to_owned()))
}

fn directive<'a>(policy: &'a str, name: &str) -> Option<&'a str> {
    policy.split(';').find_map(|value| {
        let value = value.trim_ascii();
        let token = value.split_ascii_whitespace().next()?;
        token
            .eq_ignore_ascii_case(name)
            .then_some(&value[token.len()..])
    })
}

fn blocks_handler(serialized: &str, from_header: bool) -> bool {
    serialized.split(',').any(|policy| {
        if from_header
            && directive(policy, "sandbox").is_some_and(|tokens| {
                !tokens
                    .split_ascii_whitespace()
                    .any(|token| token.eq_ignore_ascii_case("allow-scripts"))
            })
        {
            return true;
        }
        let sources = ["script-src-attr", "script-src", "default-src"]
            .into_iter()
            .find_map(|name| directive(policy, name));
        sources.is_some_and(|sources| {
            let mut inline = false;
            for token in sources.split_ascii_whitespace() {
                let token = token.to_ascii_lowercase();
                if token == "'strict-dynamic'"
                    || ["'nonce-", "'sha256-", "'sha384-", "'sha512-"]
                        .iter()
                        .any(|prefix| token.starts_with(prefix) && token.ends_with('\''))
                {
                    // No unsafe-hashes exception is implemented for these
                    // handlers. A nonce never authorizes an HTML attribute.
                    return true;
                }
                inline |= token == "'unsafe-inline'";
            }
            !inline
        })
    })
}

/// Enforced script-attribute policy is monotonic within an active document.
/// A page must not reactivate a blocked handler by removing an applied meta.
pub(crate) fn capture_policy(host: &mut HostState) {
    host.markup.body_load_inline_blocked = policy_blocks_body_load(host);
}

pub(crate) fn policy_blocks_body_load(host: &HostState) -> bool {
    if host.markup.body_load_inline_blocked
        || host.document_response_headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("content-security-policy") && blocks_handler(value, true)
        })
    {
        return true;
    }
    let dom = &host.dom;
    let head = html_child(dom, dom.document(), &["html"])
        .and_then(|root| html_child(dom, root, &["head"]));
    head.is_some_and(|head| {
        let ns = Namespace::from("");
        let equiv = LocalName::from("http-equiv");
        let content = LocalName::from("content");
        dom.dom_children(head).any(|node| {
            dom.element_name(node)
                .is_some_and(|name| name.ns.as_str() == HTML && name.local.as_str() == "meta")
                && dom
                    .attribute(node, &ns, &equiv)
                    .is_some_and(|name| name.eq_ignore_ascii_case("content-security-policy"))
                && dom
                    .attribute(node, &ns, &content)
                    .is_some_and(|value| blocks_handler(value, false))
        })
    })
}

fn active_owner<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
) -> Result<Option<adoption::OwnedNode>, E::Error> {
    let document = cx.arg(0);
    let Some(owner) = cx.owned_node(&document)? else {
        return Ok(None);
    };
    let realm = cx.current_realm();
    if owner.owner_realm() != realm {
        return Ok(None);
    }
    let active = {
        let host = owner.host().borrow();
        owner.id() == host.dom.document()
            && host
                .agent
                .upgrade()
                .is_some_and(|agent| agent.borrow().frames.document_is_active(realm))
    };
    Ok(active.then_some(owner))
}

/// The owner is the actual document of this Window, not the caller's global,
/// a detached node-document, or a retired document at the same WindowProxy.
pub(super) struct BodyLoadState;
impl<E: ScriptEngine> NativeFn<E> for BodyLoadState {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let capture = cx.arg(1);
        let capture = cx.value_to_string(&capture)? == "capture";
        let Some(owner) = active_owner::<E>(cx)? else {
            return cx.make_string("inactive");
        };
        let element = cx.arg(2);
        if let Some(element) = cx.owned_node(&element)? {
            let valid = element.owner_realm() == owner.owner_realm()
                && element.with_dom(|dom| {
                    !dom.is_in_template_contents(element.id())
                        && dom.tree_root(element.id()).is_none_or(|root| {
                            dom.kind(root) != NodeKind::Document || root == owner.id()
                        })
                });
            if !valid {
                return cx.make_string("inactive");
            }
        }
        let mut host = owner.host().borrow_mut();
        if capture {
            capture_policy(&mut host);
        }
        let state = if host.markup.body_load_scripting_disabled {
            "disabled"
        } else if capture && host.markup.body_load_inline_blocked {
            "blocked"
        } else {
            "allowed"
        };
        drop(host);
        cx.make_string(state)
    }
}

pub(super) struct TakeParsedBodyLoad;
impl<E: ScriptEngine> NativeFn<E> for TakeParsedBodyLoad {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(owner) = active_owner::<E>(cx)? else {
            return Ok(cx.make_null());
        };
        let source = owner.host().borrow_mut().markup.parsed_body_load.take();
        match source {
            Some(source) => cx.make_string(&source),
            None => Ok(cx.make_null()),
        }
    }
}
