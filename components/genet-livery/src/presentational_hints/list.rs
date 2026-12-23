use livery::values::{CounterInstance, CounterOperation, CounterReset, CounterSet, CounterStart};

use super::*;

const COUNTER: &str = "list-item";

pub(super) fn collect<D>(
    dom: &D,
    id: D::NodeId,
    local: &str,
    hints: &mut PresentationalHints<D::NodeId>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if let Some(style) = html_attribute(dom, id, "type")
        .and_then(|kind| list_style(local, kind))
        .and_then(|name| name.parse().ok())
    {
        push_value(
            hints.declarations_for_mut(id),
            PropertyId::ListStyleType,
            PropertyValue::ListStyleType(style),
        );
    }
    match local {
        "ol" => {
            let start = ordinal(dom, id, "start");
            let start = if html_attribute(dom, id, "reversed").is_some() {
                CounterStart::Reversed(start.map(|start| start.saturating_add(1)))
            } else if let Some(start) = start {
                CounterStart::Value(start.saturating_sub(1))
            } else {
                return;
            };
            push_value(
                hints.declarations_for_mut(id),
                PropertyId::CounterReset,
                PropertyValue::CounterReset(CounterReset(vec![CounterInstance {
                    name: COUNTER.to_owned(),
                    start,
                }])),
            );
        },
        "li" => {
            if let Some(value) = ordinal(dom, id, "value") {
                push_value(
                    hints.declarations_for_mut(id),
                    PropertyId::CounterSet,
                    PropertyValue::CounterSet(CounterSet(vec![CounterOperation {
                        name: COUNTER.to_owned(),
                        value,
                    }])),
                );
            }
        },
        _ => {},
    }
}

fn ordinal<D: LayoutDom>(dom: &D, id: D::NodeId, attribute: &str) -> Option<i32> {
    let value = parse_integer(html_attribute(dom, id, attribute)?)?;
    i32::try_from(value).ok()
}

fn list_style(local: &str, kind: &str) -> Option<&'static str> {
    if local != "ul" {
        let ordered = match kind {
            "1" => Some("decimal"),
            "a" => Some("lower-alpha"),
            "A" => Some("upper-alpha"),
            "i" => Some("lower-roman"),
            "I" => Some("upper-roman"),
            _ => None,
        };
        if ordered.is_some() {
            return ordered;
        }
    }
    if local == "ol" {
        return None;
    }
    ["none", "disc", "circle", "square"]
        .into_iter()
        .find(|name| kind.eq_ignore_ascii_case(name))
}
