use super::query_traverse::states_for;
use super::tree::append_each;
use super::*;

fn is_html(dom: &ScriptedDom, id: NodeId, names: &[&str]) -> bool {
    dom.element_name(id)
        .is_some_and(|name| name.ns == markup5ever::ns!(html) && names.contains(&name.local.as_str()))
}

fn children(dom: &ScriptedDom, parent: NodeId, names: &[&str]) -> Vec<NodeId> {
    dom.dom_children(parent)
        .filter(|&child| is_html(dom, child, names))
        .collect()
}

fn table_parts(dom: &ScriptedDom, id: NodeId) -> Vec<NodeId> {
    if is_html(dom, id, &["tr"]) {
        return children(dom, id, &["td", "th"]);
    }
    if !is_html(dom, id, &["table"]) {
        return children(dom, id, &["tr"]);
    }
    let rows_of = |group: &str| {
        children(dom, id, &[group])
            .into_iter()
            .flat_map(|section| children(dom, section, &["tr"]))
            .collect::<Vec<_>>()
    };
    let mut rows = rows_of("thead");
    for child in children(dom, id, &["tr", "tbody"]) {
        if is_html(dom, child, &["tr"]) {
            rows.push(child);
        } else {
            rows.extend(children(dom, child, &["tr"]));
        }
    }
    rows.extend(rows_of("tfoot"));
    rows
}

pub(crate) struct TableParts;
impl<E: ScriptEngine> NativeFn<E> for TableParts {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let owner = cx.arg(0);
        let Some(owner) = cx.owned_node(&owner)? else {
            return Ok(cx.undefined());
        };
        let which = cx.arg(1);
        let which = cx.key_from_value(&which)?;
        let parts = owner.with_dom(|dom| match which.as_str() {
            "tbody" => children(dom, owner.id(), &["tbody"]),
            _ => table_parts(dom, owner.id()),
        });
        if matches!(which.as_str(), "tbody" | "all") {
            let append = cx.arg(2);
            return append_each::<E>(cx, parts, &append);
        }
        if which == "count" {
            return cx.make_string(&parts.len().to_string());
        }
        let part = match which.parse::<usize>() {
            Ok(index) => parts.get(index),
            Err(_) => parts.last(),
        };
        match part {
            Some(part) => reflect_pinned::<E>(cx, part.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct Closest;
impl<E: ScriptEngine> NativeFn<E> for Closest {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let element = cx.arg(0);
        let text = cx.arg(1);
        let text = String::from_utf16_lossy(&cx.value_to_dom_string(&text)?);
        let selectors = match crate::selector::parse(&text) {
            Ok(selectors) => selectors,
            Err(error) => return cx.make_string(&format!("syntax:{error}")),
        };
        let Some(id) = cx.owned_node(&element)? else {
            return Ok(cx.make_null());
        };
        let html = cx.arg(2);
        let html = cx.value_to_string(&html)? == "true";
        let found = id.with_host(|host| {
            let states = states_for(&text, host);
            crate::selector::closest(&selectors, &host.dom, &states, id.id(), html)
        });
        match found {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct FormControlEach;
impl<E: ScriptEngine> NativeFn<E> for FormControlEach {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let owner = cx.arg(0);
        let Some(owner) = cx.owned_node(&owner)? else {
            return Ok(cx.undefined());
        };
        let kind = cx.arg(1);
        let kind = cx.key_from_value(&kind)?;
        let id = owner.id();
        let controls = owner.with_dom(|dom| match kind.as_str() {
            "form" => dom.associated_form_controls(id),
            "elements" => dom.form_elements(id),
            "images" => dom.form_images(id),
            "labels" => dom.control_labels(id),
            "select" => dom.select_options(id),
            "selected" => dom.selected_options(id),
            "fieldset" => dom.listed_controls_inside(id),
            _ => Vec::new(),
        });
        let append = cx.arg(2);
        append_each::<E>(cx, controls, &append)
    }
}

pub(crate) struct InputNumber;
impl<E: ScriptEngine> NativeFn<E> for InputNumber {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let input = cx.arg(0);
        let Some(input) = cx.owned_node(&input)? else {
            return cx.make_string("none");
        };
        let (op, given) = (cx.arg(1), cx.arg(2));
        let op = cx.key_from_value(&op)?;
        let given = cx.value_to_string(&given)?.parse::<f64>().ok();
        let given = given.filter(|number| number.is_finite());
        let id = input.id();
        if op == "list" {
            return match input.with_dom(|dom| dom.suggestions(id)) {
                Some(list) => reflect_pinned::<E>(cx, list.raw() as u64),
                None => Ok(cx.make_null()),
            };
        }
        let answer = input.with_dom(|dom| {
            let kind = dom.number_kind(id)?;
            if op.ends_with("ate") && !kind.has_date() {
                return None;
            }
            let read = |number: Option<f64>| number.map_or("NaN".to_owned(), |n| n.to_string());
            match op.as_str() {
                "number" => Some(read(dom.control_number(id))),
                "date" => Some(read(dom.control_date(id))),
                "step" => dom.step_control(id, given.unwrap_or(0.0)).then(String::new),
                _ => {
                    let text = given.map_or(String::new(), |number| {
                        if op == "setDate" { kind.write_date(number) } else { kind.write(number) }
                    });
                    dom.set_form_control_value(id, &text).ok().map(|()| String::new())
                },
            }
        });
        cx.make_string(answer.as_deref().unwrap_or("none"))
    }
}
