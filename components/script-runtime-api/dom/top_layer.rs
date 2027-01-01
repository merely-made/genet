use genet_events::focus::FocusScope;
use genet_scripted_dom::LayerKind;

use super::tree::append_each;
use super::*;

fn flat_parent(dom: &ScriptedDom, node: NodeId) -> Option<NodeId> {
    let Some(parent) = dom.parent(node) else {
        return dom.shadow_host_of(node);
    };
    match dom.shadow_root_of(parent) {
        Some(_) => dom.assigned_slot_of(node),
        None => Some(parent),
    }
}

fn is_inside(dom: &ScriptedDom, node: NodeId, holder: NodeId) -> bool {
    let above = |&id: &NodeId| dom.parent(id).or_else(|| dom.shadow_host_of(id));
    std::iter::successors(Some(node), above).any(|id| id == holder)
}

fn open_dialogs(dom: &ScriptedDom, root: NodeId) -> Vec<NodeId> {
    let mut stack = vec![root];
    let mut found = Vec::new();
    while let Some(node) = stack.pop() {
        let is_dialog = dom.element_name(node).is_some_and(|name| {
            name.ns == markup5ever::ns!(html) && name.local.as_str() == "dialog"
        });
        if is_dialog
            && dom
                .attribute_key(node, &markup5ever::ns!(), &LocalName::from("open"))
                .is_some()
        {
            found.push(node);
        }
        let end = stack.len();
        stack.extend(dom.shadow_root_of(node));
        stack.extend(dom.dom_children(node));
        stack[end..].reverse();
    }
    found
}

fn is_pressed_outside(owner: &adoption::OwnedNode) -> bool {
    let (pointer, geometry) = {
        let host = owner.host().borrow();
        (host.pointer, host.geometry.clone())
    };
    let (Some((x, y)), Some(geometry)) = (pointer, geometry) else {
        return false;
    };
    !geometry
        .client_rects(owner.id().raw() as u64)
        .iter()
        .any(|&[left, top, width, height]| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        })
}

pub(crate) fn details_line(changes: Vec<(NodeId, bool)>) -> String {
    let entry =
        |(id, opens): (NodeId, bool)| format!("{}{}", id.raw(), if opens { '+' } else { '-' });
    changes.into_iter().map(entry).collect::<Vec<_>>().join(",")
}

pub(crate) struct Layers;
impl<E: ScriptEngine> NativeFn<E> for Layers {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let (op, given) = (cx.arg(1), cx.arg(2));
        let op = cx.key_from_value(&op)?;
        let id = node.id();
        let answer = match op.as_str() {
            "enter" => {
                let kind = cx.key_from_value(&given)?;
                let kind = if kind == "modal" {
                    LayerKind::Modal
                } else {
                    LayerKind::Popover
                };
                node.with_dom(|dom| dom.enter_top_layer(id, kind))
            },
            "trigger" => {
                let trigger = cx.owned_node(&given)?;
                let trigger = trigger.filter(|t| std::rc::Rc::ptr_eq(t.host(), node.host()));
                if let Some(trigger) = &trigger {
                    node.with_dom(|dom| dom.set_layer_trigger(id, trigger.id()));
                }
                trigger.is_some()
            },
            "details" => {
                let changes = node.with_dom(ScriptedDom::take_details_changes);
                return cx.make_string(&details_line(changes));
            },
            "usable" => node.with_dom(|dom| FocusScope::new(dom, dom.document()).focusable(id)),
            "leave" => node.with_dom(|dom| dom.leave_top_layer(id)),
            "connected" => node.with_dom(|dom| dom.is_connected(id)),
            "outside" => is_pressed_outside(&node),
            "active" => {
                let realm = node.owner_realm();
                let agent = node.host().borrow().agent.upgrade();
                agent.is_some_and(|agent| agent.borrow().frames.document_is_active(realm))
            },
            "inside" => match cx.owned_node(&given)? {
                Some(holder) => node.with_dom(|dom| is_inside(dom, id, holder.id())),
                None => false,
            },
            "focused" => {
                node.with_dom(|dom| dom.finish_autofocus(true));
                true
            },
            "departed" => {
                let departed = node.with_dom(ScriptedDom::take_departed_layers);
                return append_each::<E>(cx, departed, &given);
            },
            "dialogs" => {
                let open = node.with_dom(|dom| open_dialogs(dom, id));
                return append_each::<E>(cx, open, &given);
            },
            _ => {
                let key = cx.key_from_value(&given)?;
                if op.as_str() == "fragment" {
                    let target = node.with_dom(|dom| layout_dom_api::fragment_target(dom, &key));
                    node.with_host(|host| {
                        host.target_node = target;
                        host.focus_start = target;
                    });
                }
                let found = node.with_dom(|dom| match op.as_str() {
                    "flatParent" => flat_parent(dom, id),
                    "fragment" => layout_dom_api::fragment_target(dom, &key),
                    "byId" => {
                        let root = std::iter::successors(Some(id), |&at| dom.parent(at)).last()?;
                        dom.element_by_id(root, &key)
                    },
                    "toFocus" => FocusScope::new(dom, dom.document()).opened(id, key == "asked"),
                    _ => None,
                });
                return match found {
                    Some(found) => reflect_pinned::<E>(cx, found.raw() as u64),
                    None => Ok(cx.make_null()),
                };
            },
        };
        if answer {
            cx.make_string("1")
        } else {
            Ok(cx.undefined())
        }
    }
}
