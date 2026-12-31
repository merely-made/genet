use super::mutation_observer::{escape_key, old_field};
use super::registries::{CopyRule, code, decode};
use super::*;
use genet_scripted_dom::{CustomElementState, ReactionCandidate};

pub(super) fn encode(candidates: &[ReactionCandidate], dom: &ScriptedDom) -> String {
    let mut out = String::new();
    for candidate in candidates {
        let node = candidate.node();
        if !dom.is_live(node) {
            continue;
        }
        let line = match candidate {
            ReactionCandidate::Upgradable(_) => upgradable(node, dom),
            ReactionCandidate::Connected(_) => format!("C\t{}", node.raw()),
            ReactionCandidate::Disconnected(_) => format!("D\t{}", node.raw()),
            ReactionCandidate::Moved(_) => format!("M\t{}", node.raw()),
            ReactionCandidate::Adopted {
                old_document,
                new_document,
                ..
            } => format!(
                "J\t{}\t{}\t{}",
                node.raw(),
                old_document.raw(),
                new_document.raw()
            ),
            ReactionCandidate::AttributeChanged {
                name,
                old_value,
                new_value,
                ..
            } => format!(
                "A\t{}\t{}\t{}\t{}\t{}",
                node.raw(),
                escape_key(&name.local),
                escape_key(&name.ns),
                old_field(old_value.as_ref()),
                old_field(new_value.as_ref()),
            ),
            ReactionCandidate::FormChanged { form, .. } => {
                let form = form.map_or_else(String::new, |form| form.raw().to_string());
                format!("F\t{}\t{form}", node.raw())
            },
            ReactionCandidate::DisabledChanged { is_disabled, .. } => {
                format!("O\t{}\t{}", node.raw(), u8::from(*is_disabled))
            },
            ReactionCandidate::RegistryUsed { registry, .. } => {
                format!("S\t{}\t{registry}", node.raw())
            },
        };
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
    }
    out
}

pub(super) fn upgradable(node: NodeId, dom: &ScriptedDom) -> String {
    let local = dom.qualified_node_name_key(node).map_or("", |name| &*name.local);
    let is_value = dom.is_value(node).map(str::to_owned);
    format!(
        "U\t{}\t{}\t{}\t{}",
        node.raw(),
        escape_key(local),
        old_field(is_value.as_ref()),
        code(dom.registry(node)),
    )
}

pub(crate) struct Upgradables;
impl<E: ScriptEngine> NativeFn<E> for Upgradables {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let Some(root) = cx.owned_node(&root)? else {
            return cx.make_string("");
        };
        let local = is_argument::<E>(cx, 1)?;
        let is_value = is_argument::<E>(cx, 2)?;
        let registry = is_argument::<E>(cx, 3)?.map(|registry| decode(&registry));
        let lines = root.with_dom(|dom| {
            let (root, is_value) = (root.id(), is_value.as_deref());
            let found = match &local {
                Some(local) => dom.upgrade_candidates_named(root, registry, local, is_value),
                None => dom.upgrade_candidates(root, registry),
            };
            let lines: Vec<_> = found.into_iter().map(|id| upgradable(id, dom)).collect();
            lines.join("\n")
        });
        cx.make_string(&lines)
    }
}

pub(crate) struct IsValue;
impl<E: ScriptEngine> NativeFn<E> for IsValue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(cx.make_null());
        };
        match node.with_dom(|dom| dom.is_value(node.id()).map(str::to_owned)) {
            Some(value) => cx.key_to_value(&value),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct Connected;
impl<E: ScriptEngine> NativeFn<E> for Connected {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let is_connected = match cx.owned_node(&node)? {
            Some(node) => node.with_dom(|dom| dom.is_connected(node.id())),
            None => false,
        };
        if is_connected {
            cx.make_string("1")
        } else {
            Ok(cx.undefined())
        }
    }
}

pub(crate) struct SetPrefix;
impl<E: ScriptEngine> NativeFn<E> for SetPrefix {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (node, prefix) = (cx.arg(0), cx.arg(1));
        let prefix = cx.key_from_value(&prefix)?;
        if let Some(node) = cx.owned_node(&node)? {
            node.with_dom(|dom| dom.set_name_prefix(node.id(), &prefix));
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct CreateLike;
impl<E: ScriptEngine> NativeFn<E> for CreateLike {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let source = cx.arg(0);
        let rule = CopyRule::read::<E>(cx, 1)?;
        let Some(source) = cx.owned_node(&source)? else {
            return Ok(cx.undefined());
        };
        let (name, is_value, registry) = source.with_dom(|dom| {
            let name = dom.qualified_node_name_key(source.id()).cloned();
            let is_value = dom.is_value(source.id()).map(str::to_owned);
            (name, is_value, dom.registry(source.id()))
        });
        let (Some(name), Some(host)) = (name, super::adoption::current_host(cx)) else {
            return Ok(cx.undefined());
        };
        let copy = {
            let dom = &mut host.borrow_mut().dom;
            let copy = create_named(dom, name, is_value.as_deref());
            dom.set_registry(copy, rule.apply(registry));
            copy
        };
        reflect_pinned::<E>(cx, copy.raw())
    }
}

pub(super) fn create_named(
    dom: &mut ScriptedDom,
    name: QualName,
    is_value: Option<&str>,
) -> NodeId {
    let id = dom.create_element_key(name);
    if let Some(value) = is_value {
        dom.set_is_value(id, value);
    }
    id
}

pub(super) fn is_argument<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    index: usize,
) -> Result<Option<String>, E::Error> {
    let value = cx.arg(index);
    let value = cx.key_from_value(&value)?;
    Ok(value.strip_prefix('=').map(str::to_owned))
}

pub(crate) struct State;
impl<E: ScriptEngine> NativeFn<E> for State {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let state = match cx.owned_node(&node)? {
            Some(raw) => raw.with_dom(|dom| dom.custom_element_state(raw.id())),
            None => CustomElementState::default(),
        };
        cx.make_string(state.as_str())
    }
}

pub(crate) struct SetState;
impl<E: ScriptEngine> NativeFn<E> for SetState {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let state_v = cx.arg(1);
        let text = cx.value_to_string(&state_v)?;
        let Some(state) = CustomElementState::parse(&text) else {
            return Err(cx.error("unknown custom element state"));
        };
        let set = match cx.owned_node(&node)? {
            Some(raw) => raw.with_dom(|dom| dom.set_custom_element_state(raw.id(), state)),
            None => false,
        };
        cx.make_string(if set { "1" } else { "0" })
    }
}

pub(crate) struct SetRecording;
impl<E: ScriptEngine> NativeFn<E> for SetRecording {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let on = cx.value_to_string(&arg)? == "1";
        with_dom::<E, _>(cx, |dom| dom.set_reaction_recording(on));
        Ok(cx.undefined())
    }
}

pub(crate) struct Take;
impl<E: ScriptEngine> NativeFn<E> for Take {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let encoded = with_dom::<E, _>(cx, |dom| {
            let candidates = dom.take_reaction_candidates();
            encode(&candidates, dom)
        })
        .unwrap_or_default();
        cx.make_string(&encoded)
    }
}

pub(crate) struct Adopted;
impl<E: ScriptEngine> NativeFn<E> for Adopted {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let old_v = cx.arg(1);
        let new_v = cx.arg(2);
        let (Some(root), Some(old_doc), Some(new_doc)) = (
            cx.owned_node(&root)?,
            cx.owned_node(&old_v)?,
            cx.owned_node(&new_v)?,
        ) else {
            return Ok(cx.undefined());
        };
        let (old_id, new_id) = (old_doc.id(), new_doc.id());
        root.with_dom(|dom| dom.record_adopted(root.id(), old_id, new_id));
        Ok(cx.undefined())
    }
}

pub(crate) struct ReactionMembers;
impl<E: ScriptEngine> NativeFn<E> for ReactionMembers {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let text = super::html_interfaces_generated::CE_REACTIONS
            .iter()
            .map(|(iface, member)| format!("{iface}.{member}"))
            .collect::<Vec<_>>()
            .join(",");
        cx.make_string(&text)
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<State>("__ceState", 1)?;
    engine.set_function::<SetState>("__ceSetState", 2)?;
    engine.set_function::<SetRecording>("__ceRecording", 1)?;
    engine.set_function::<Take>("__ceTake", 0)?;
    engine.set_function::<Adopted>("__ceAdopted", 3)?;
    engine.set_function::<Upgradables>("__ceUpgradables", 4)?;
    engine.set_function::<IsValue>("__ceIsValue", 1)?;
    engine.set_function::<SetPrefix>("__ceSetPrefix", 2)?;
    engine.set_function::<Connected>("__ceConnected", 1)?;
    engine.set_function::<CreateLike>("__ceCreateLike", 2)?;
    engine.set_function::<ReactionMembers>("__ceReactionMembers", 0)?;
    Ok(())
}
