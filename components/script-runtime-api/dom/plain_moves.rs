use genet_scripted_dom::CustomElementState;

use super::adoption::{current_host, owner_host};
use super::markup_insertion::scripts_to_prepare;
use super::*;
use crate::SharedHost;
use crate::scripts::facts::is_script;

pub(super) fn local_host<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<SharedHost> {
    let host = current_host(cx)?;
    let retired = retained::is_retired(&host, cx.current_realm());
    (!retired).then_some(host)
}

pub(super) fn local_node<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    host: &SharedHost,
    value: &E::Value,
) -> Option<NodeId> {
    let id = NodeId::from_raw(cx.reflector_data(value)?);
    let realm = cx.current_realm();
    owner_host(host, id)
        .is_some_and(|(owner, found)| owner == realm && Rc::ptr_eq(&found, host))
        .then_some(id)
}

pub(super) fn is_frame(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.element_name(node)
        .is_some_and(|name| name.local.as_str() == "iframe")
}

pub(super) fn any_inside(dom: &ScriptedDom, root: NodeId, wanted: impl Fn(NodeId) -> bool) -> bool {
    let mut open = vec![root];
    while let Some(node) = open.pop() {
        if wanted(node) {
            return true;
        }
        open.extend(dom.shadow_root_of(node));
        open.extend(dom.dom_children(node));
    }
    false
}

fn is_leaf(dom: &ScriptedDom, node: NodeId) -> bool {
    dom.dom_children(node).next().is_none()
        && dom.shadow_root_of(node).is_none()
        && dom.template_contents_of(node).is_none()
}

fn holds(dom: &ScriptedDom, node: NodeId, inner: NodeId) -> bool {
    let mut current = Some(inner);
    while let Some(at) = current {
        if at == node {
            return true;
        }
        current = dom
            .parent(at)
            .or_else(|| dom.shadow_host_of(at))
            .or_else(|| dom.template_host_of(at));
    }
    false
}

pub(super) fn in_main_document(dom: &ScriptedDom, node: NodeId, known: bool) -> bool {
    match dom.tree_root(node) {
        Some(root) if root == dom.document() => true,
        Some(root) => dom.kind(root) != NodeKind::Document && known,
        None => false,
    }
}

fn can_move(
    dom: &ScriptedDom,
    parent: NodeId,
    node: NodeId,
    before: Option<NodeId>,
    (parent_known, node_known): (bool, bool),
) -> bool {
    matches!(
        dom.kind(parent),
        NodeKind::Element | NodeKind::DocumentFragment | NodeKind::ShadowRoot
    ) && matches!(
        dom.kind(node),
        NodeKind::Element
            | NodeKind::Text
            | NodeKind::Comment
            | NodeKind::CdataSection
            | NodeKind::ProcessingInstruction
    ) && node != parent
        && before.is_none_or(|before| dom.parent(before) == Some(parent))
        && in_main_document(dom, parent, parent_known)
        && in_main_document(dom, node, node_known || dom.parent(node).is_none())
        && (is_leaf(dom, node) || !holds(dom, node, parent))
        && (!dom.has_frame_elements() || !any_inside(dom, node, |inside| is_frame(dom, inside)))
}

pub(super) fn mutation_steps(host: &HostState, target: NodeId) -> bool {
    host.dom.has_slot_changes()
        || host
            .dom
            .element_name(target)
            .is_some_and(|name| matches!(name.local.as_str(), "head" | "meta" | "html"))
        || host
            .agent
            .upgrade()
            .is_some_and(|agent| agent.borrow().dom_adoption.is_observed())
}

fn waits_for_script(host: &HostState, parent: NodeId, node: NodeId) -> bool {
    (is_script(&host.dom, parent) && !scripts_to_prepare(host, parent, false).is_empty())
        || (any_inside(&host.dom, node, |inside| is_script(&host.dom, inside))
            && !scripts_to_prepare(host, node, true).is_empty())
}

fn steps<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    mutation: bool,
    script: bool,
) -> Result<E::Value, E::Error> {
    match (mutation, script) {
        (false, false) => Ok(cx.undefined()),
        (true, false) => cx.make_string("m"),
        (false, true) => cx.make_string("s"),
        (true, true) => cx.make_string("ms"),
    }
}

pub(crate) struct PlainInsert;
impl<E: ScriptEngine> NativeFn<E> for PlainInsert {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (parent, node, before, mode) = (cx.arg(0), cx.arg(1), cx.arg(2), cx.arg(3));
        let Some(host) = local_host::<E>(cx) else {
            return Ok(cx.make_null());
        };
        let (Some(parent), Some(node)) = (
            local_node::<E>(cx, &host, &parent),
            local_node::<E>(cx, &host, &node),
        ) else {
            return Ok(cx.make_null());
        };
        let mode = cx.value_to_string(&mode)?;
        let before = if mode.contains('b') {
            match local_node::<E>(cx, &host, &before) {
                Some(before) => Some(before),
                None => return Ok(cx.make_null()),
            }
        } else {
            None
        };
        let known = (!mode.contains('p'), !mode.contains('n'));
        if !can_move(&host.borrow().dom, parent, node, before, known) {
            return Ok(cx.make_null());
        }
        {
            let mut host = host.borrow_mut();
            host.settle_document_base();
            match before {
                Some(_) => host.dom.insert_before(parent, node, before),
                None => host.dom.append_child(parent, node),
            }
            host.settle_document_base();
        }
        root_connected_subtree::<E>(cx, node);
        let (mutation, script) = {
            let host = host.borrow();
            (
                mutation_steps(&host, parent),
                waits_for_script(&host, parent, node),
            )
        };
        steps::<E>(cx, mutation, script)
    }
}

pub(crate) struct PlainRemove;
impl<E: ScriptEngine> NativeFn<E> for PlainRemove {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (parent, node) = (cx.arg(0), cx.arg(1));
        let Some(host) = local_host::<E>(cx) else {
            return Ok(cx.make_null());
        };
        let (Some(parent), Some(node)) = (
            local_node::<E>(cx, &host, &parent),
            local_node::<E>(cx, &host, &node),
        ) else {
            return Ok(cx.make_null());
        };
        let plain = {
            let host = host.borrow();
            let dom = &host.dom;
            dom.kind(node) != NodeKind::Attribute
                && dom.parent(node) == Some(parent)
                && (!host.has_live_frames()
                    || !any_inside(dom, node, |inside| is_frame(dom, inside)))
        };
        if !plain {
            return Ok(cx.make_null());
        }
        let mutation = {
            let mut host = host.borrow_mut();
            host.settle_document_base();
            host.dom.remove_child(node);
            host.settle_document_base();
            mutation_steps(&host, parent)
        };
        steps::<E>(cx, mutation, false)
    }
}

pub(crate) struct MutationDue;
impl<E: ScriptEngine> NativeFn<E> for MutationDue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target = cx.arg(0);
        let due = match (local_host::<E>(cx), cx.reflector_data(&target)) {
            (Some(host), Some(raw)) if host.borrow().dom.is_live(NodeId::from_raw(raw)) => {
                mutation_steps(&host.borrow(), NodeId::from_raw(raw))
            },
            _ => true,
        };
        steps::<E>(cx, due, false)
    }
}

pub(crate) struct ComposedRoot;
impl<E: ScriptEngine> NativeFn<E> for ComposedRoot {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let id = node.id();
        match node.with_dom(|dom| match dom.kind(id) {
            NodeKind::Attribute => None,
            _ => dom.tree_root(id),
        }) {
            Some(root) => reflect_pinned::<E>(cx, root.raw()),
            None => Ok(cx.undefined()),
        }
    }
}

pub(crate) fn node_type_number(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Element => 1,
        NodeKind::Attribute => 2,
        NodeKind::Text => 3,
        NodeKind::CdataSection => 4,
        NodeKind::ProcessingInstruction => 7,
        NodeKind::Comment => 8,
        NodeKind::Document => 9,
        NodeKind::Doctype => 10,
        NodeKind::DocumentFragment | NodeKind::ShadowRoot => 11,
    }
}

pub(crate) struct NodeFacts;
impl<E: ScriptEngine> NativeFn<E> for NodeFacts {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let id = node.id();
        let facts = node.with_dom(|dom| {
            if dom.kind(id) != NodeKind::Element {
                return Some(node_type_number(dom.kind(id)).to_string());
            }
            let name = dom.qualified_node_name_key(id)?;
            let kind = match name.ns.as_str() {
                "http://www.w3.org/1999/xhtml" => 'h',
                "http://www.w3.org/2000/svg" => 's',
                _ => 'o',
            };
            let state = match dom.custom_element_state(id) {
                CustomElementState::Custom => 'c',
                CustomElementState::Failed => 'f',
                _ => '-',
            };
            Some(format!("{kind}{state}{}", name.local.as_str()))
        });
        match facts {
            Some(facts) => cx.key_to_value(&facts),
            None => Ok(cx.undefined()),
        }
    }
}

pub(crate) struct FrameInside;
impl<E: ScriptEngine> NativeFn<E> for FrameInside {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let id = node.id();
        if node.with_dom(|dom| any_inside(dom, id, |inside| is_frame(dom, inside))) {
            cx.make_string("1")
        } else {
            Ok(cx.undefined())
        }
    }
}
