use genet_scripted_dom::{FormEntryValue, OwnValue};
use layout_dom_api::ValidityState;

use super::tree::append_each;
use super::*;

fn flags(bits: u32) -> ValidityState {
    let has = |place: u32| bits & (1 << place) != 0;
    ValidityState {
        bad_input: has(0),
        custom_error: has(1),
        pattern_mismatch: has(2),
        range_overflow: has(3),
        range_underflow: has(4),
        step_mismatch: has(5),
        too_long: has(6),
        too_short: has(7),
        type_mismatch: has(8),
        value_missing: has(9),
    }
}

fn own_value<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Option<OwnValue>, E::Error> {
    let (kind, data) = (cx.arg(2), cx.arg(3));
    let kind = cx.key_from_value(&kind)?;
    if kind == "none" {
        return Ok(None);
    }
    let mut entries = crate::form_data::entries::<E>(cx, data)?;
    if kind == "entries" {
        return Ok(Some(OwnValue::Entries(entries)));
    }
    let value = entries.pop().map(|entry| entry.value);
    Ok(Some(OwnValue::One(
        value.unwrap_or(FormEntryValue::Text(String::new())),
    )))
}

pub(crate) struct Internals;
impl<E: ScriptEngine> NativeFn<E> for Internals {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let id = node.id();
        let (op, name) = (cx.arg(1), cx.arg(2));
        let (op, name) = (cx.key_from_value(&op)?, cx.key_from_value(&name)?);
        let given = cx.arg(3);
        match op.as_str() {
            "control" => node.with_dom(|dom| dom.become_form_control(id)),
            "value" => {
                let value = own_value::<E>(cx)?;
                node.with_dom(|dom| dom.set_own_value(id, value));
            },
            "validity" => {
                let message = cx.key_from_value(&given)?;
                let bits = name.parse().unwrap_or(0);
                node.with_dom(|dom| dom.set_own_validity(id, flags(bits), &message));
            },
            "anchor" => {
                let anchor = cx.owned_node(&given)?.map(|anchor| anchor.id());
                let is_inside = node.with_dom(|dom| {
                    let above = |id: &NodeId| dom.parent(*id).or_else(|| dom.shadow_host_of(*id));
                    let is_inside = anchor.is_none_or(|anchor| {
                        std::iter::successors(Some(anchor), above).any(|above| above == id)
                    });
                    if is_inside {
                        dom.set_own_validity_anchor(id, anchor);
                    }
                    is_inside
                });
                return cx.make_string(if is_inside { "1" } else { "0" });
            },
            "shadow" => {
                return match node.with_dom(|dom| dom.shadow_root_for_internals(id)) {
                    Some(root) => reflect_pinned::<E>(cx, root.raw()),
                    None => Ok(cx.make_null()),
                };
            },
            "enter" | "leave" => {
                node.with_dom(|dom| dom.set_own_state(id, &name, op == "enter"));
            },
            "default" => {
                let value = cx.key_from_value(&given)?;
                node.with_dom(|dom| dom.set_default_attribute(id, &name, Some(&value)));
            },
            "noDefault" => node.with_dom(|dom| dom.set_default_attribute(id, &name, None)),
            "defaultOf" => {
                let value =
                    node.with_dom(|dom| dom.own_default_attribute(id, &name).map(str::to_owned));
                return match value {
                    Some(value) => cx.make_string(&value),
                    None => Ok(cx.make_null()),
                };
            },
            "links" | "defaultLinks" => {
                let linked = node.with_dom(|dom| {
                    if op == "links" {
                        dom.own_links(id, &name)
                    } else {
                        dom.default_links(id, &name)
                    }
                });
                let Some(linked) = linked else {
                    return Ok(cx.make_null());
                };
                append_each::<E>(cx, linked, &given)?;
                return cx.make_string("1");
            },
            "link" | "defaultLink" => {
                let mut linked = Vec::new();
                for place in 3.. {
                    let next = cx.arg(place);
                    let Some(next) = cx.owned_node(&next)? else {
                        break;
                    };
                    linked.push(next.id());
                }
                let is_default = op == "defaultLink";
                node.with_dom(|dom| dom.link_elements(id, &name, is_default, Some(linked)));
            },
            "noDefaultLink" => {
                node.with_dom(|dom| dom.link_elements(id, &name, true, None));
            },
            _ => {},
        }
        Ok(cx.undefined())
    }
}
