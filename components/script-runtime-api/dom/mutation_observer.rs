use super::*;
use genet_scripted_dom::{CharacterData, ObservedMutation};

pub(super) fn escape_key(key: &str) -> String {
    escape_units(genet_scripted_dom::fragment_strings::key_units(key))
}

fn escape_char(c: char, out: &mut String) {
    match c {
        '\\' => out.push_str("\\\\"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        _ => out.push(c),
    }
}

fn old_character_data(value: Option<&CharacterData>) -> String {
    let Some(value) = value else {
        return "0\t".to_owned();
    };
    let mut units = Vec::new();
    value.append_units_to(&mut units);
    format!("1\t{}", escape_units(units))
}

fn escape_units(units: Vec<u16>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for decoded in char::decode_utf16(units) {
        match decoded {
            Ok(c) => escape_char(c, &mut out),
            Err(unpaired) => write!(out, "\\u{:04X}", unpaired.unpaired_surrogate()).unwrap(),
        }
    }
    out
}

fn ids(list: &[NodeId], dom: &ScriptedDom) -> String {
    list.iter()
        .filter(|&&id| dom.is_live(id))
        .map(|id| id.raw().to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn id_or_blank(id: Option<NodeId>, dom: &ScriptedDom) -> String {
    match id {
        Some(id) if dom.is_live(id) => id.raw().to_string(),
        _ => String::new(),
    }
}

pub(super) fn old_field(old: Option<&String>) -> String {
    match old {
        Some(value) => format!("1\t{}", escape_key(value)),
        None => "0\t".to_owned(),
    }
}

pub(super) fn encode(records: &[ObservedMutation], dom: &ScriptedDom) -> String {
    let mut out = String::new();
    for record in records {
        let line = match record {
            ObservedMutation::ChildList {
                target,
                added,
                removed,
                previous_sibling,
                next_sibling,
                ancestors,
            } => {
                if !dom.is_live(*target) {
                    continue;
                }
                format!(
                    "C\t{}\t{}\t{}\t{}\t{}\t{}",
                    target.raw(),
                    id_or_blank(*previous_sibling, dom),
                    id_or_blank(*next_sibling, dom),
                    ids(added, dom),
                    ids(removed, dom),
                    ids(ancestors, dom),
                )
            },
            ObservedMutation::Attributes {
                target,
                name,
                old_value,
                ancestors,
            } => {
                if !dom.is_live(*target) {
                    continue;
                }
                format!(
                    "A\t{}\t{}\t{}\t{}\t{}",
                    target.raw(),
                    escape_key(&name.local),
                    escape_key(&name.ns),
                    old_field(old_value.as_ref()),
                    ids(ancestors, dom),
                )
            },
            ObservedMutation::CharacterData {
                target,
                old_value,
                ancestors,
            } => {
                if !dom.is_live(*target) {
                    continue;
                }
                format!(
                    "D\t{}\t{}\t{}",
                    target.raw(),
                    old_character_data(old_value.as_ref()),
                    ids(ancestors, dom),
                )
            },
        };
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
    }
    out
}

pub(crate) struct SetObserving;
impl<E: ScriptEngine> NativeFn<E> for SetObserving {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let on = cx.value_to_string(&arg)? == "1";
        with_dom::<E, _>(cx, |dom| dom.set_observing(on));
        Ok(cx.undefined())
    }
}

pub(crate) struct SetGroup;
impl<E: ScriptEngine> NativeFn<E> for SetGroup {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let on = cx.value_to_string(&arg)? == "1";
        with_dom::<E, _>(cx, |dom| dom.set_observer_group(on));
        Ok(cx.undefined())
    }
}

pub(crate) struct TakeRecords;
impl<E: ScriptEngine> NativeFn<E> for TakeRecords {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let encoded = with_dom::<E, _>(cx, |dom| {
            let records = dom.take_observed();
            encode(&records, dom)
        })
        .unwrap_or_default();
        cx.make_string(&encoded)
    }
}
