use crate::OwnerResolvedCx as _;
use genet_scripted_dom::{
    AttachShadowError, ShadowRootInit, ShadowRootMode, SlotAssignmentMode, may_host_shadow_tree,
};

use super::*;

fn parse_raw_ids(list: &str) -> Vec<NodeId> {
    list.split(',')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .map(NodeId::from_raw)
        .collect()
}

fn join_raw_ids(ids: &[NodeId]) -> String {
    ids.iter()
        .map(|id| id.raw().to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) struct MayHostShadow;
impl<E: ScriptEngine> NativeFn<E> for MayHostShadow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let local = cx.value_to_string(&arg)?;
        cx.make_string(if may_host_shadow_tree(&local) {
            "1"
        } else {
            "0"
        })
    }
}

pub(crate) struct AttachShadow;
impl<E: ScriptEngine> NativeFn<E> for AttachShadow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let host = cx.arg(0);
        let Some(raw) = cx.owned_node(&host)? else {
            return cx.make_string("NotSupportedError");
        };
        let mode_v = cx.arg(1);
        let mode = cx.value_to_string(&mode_v)?;
        let Some(mode) = ShadowRootMode::parse(&mode) else {
            return cx.make_string("TypeError");
        };
        let flag = |cx: &mut E::CallCx<'_>, index: usize| -> Result<bool, E::Error> {
            let value = cx.arg(index);
            Ok(cx.value_to_string(&value)? == "1")
        };
        let delegates_focus = flag(cx, 2)?;
        let clonable = flag(cx, 3)?;
        let serializable = flag(cx, 4)?;
        let assignment_v = cx.arg(5);
        let assignment = cx.value_to_string(&assignment_v)?;
        let init = ShadowRootInit {
            mode,
            delegates_focus,
            clonable,
            serializable,
            slot_assignment: SlotAssignmentMode::parse(&assignment)
                .unwrap_or(SlotAssignmentMode::Named),
        };
        let host_id = raw.id();
        let outcome = with_dom::<E, _>(cx, |dom| {
            let local = dom
                .element_name(host_id)
                .filter(|name| name.ns == markup5ever::ns!(html))
                .map(|name| name.local.as_str().to_owned());
            match local {
                Some(local) if may_host_shadow_tree(&local) => dom.attach_shadow(host_id, init),
                _ => Err(AttachShadowError::NotSupported),
            }
        });
        match outcome {
            Some(Ok(root)) => reflect_pinned::<E>(cx, root.raw() as u64),
            Some(Err(AttachShadowError::NotSupported)) => cx.make_string("NotSupportedError"),
            Some(Err(AttachShadowError::AlreadyAttached)) => cx.make_string("NotSupportedError"),
            None => cx.make_string("NotSupportedError"),
        }
    }
}

pub(crate) struct ShadowRootOf;
impl<E: ScriptEngine> NativeFn<E> for ShadowRootOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let host = cx.arg(0);
        let Some(raw) = cx.owned_node(&host)? else {
            return Ok(cx.make_null());
        };
        let found = raw.with_dom(|dom| dom.shadow_root_of(raw.id()));
        match found {
            Some(root) => reflect_pinned::<E>(cx, root.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct ShadowHostOf;
impl<E: ScriptEngine> NativeFn<E> for ShadowHostOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let Some(raw) = cx.owned_node(&root)? else {
            return Ok(cx.make_null());
        };
        let found = raw.with_dom(|dom| dom.shadow_host_of(raw.id()));
        match found {
            Some(host) => reflect_pinned::<E>(cx, host.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct ShadowInitOf;
impl<E: ScriptEngine> NativeFn<E> for ShadowInitOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let root = cx.arg(0);
        let Some(raw) = cx.owned_node(&root)? else {
            return cx.make_string("");
        };
        let init = raw.with_dom(|dom| dom.shadow_init(raw.id()));
        let text = match init {
            Some(init) => format!(
                "{},{},{},{},{}",
                init.mode.as_str(),
                u8::from(init.delegates_focus),
                u8::from(init.clonable),
                u8::from(init.serializable),
                init.slot_assignment.as_str(),
            ),
            None => String::new(),
        };
        cx.make_string(&text)
    }
}

pub(crate) struct AssignedSlotOf;
impl<E: ScriptEngine> NativeFn<E> for AssignedSlotOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(raw) = cx.owned_node(&node)? else {
            return Ok(cx.make_null());
        };
        let found = raw.with_dom(|dom| dom.assigned_slot_of(raw.id()));
        match found {
            Some(slot) => reflect_pinned::<E>(cx, slot.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct AssignedNodesOf;
impl<E: ScriptEngine> NativeFn<E> for AssignedNodesOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let slot = cx.arg(0);
        let Some(raw) = cx.owned_node(&slot)? else {
            return cx.make_string("");
        };
        let ids = raw.with_dom(|dom| dom.assigned_nodes_of(raw.id()));
        let text = join_raw_ids(&ids);
        cx.make_string(&text)
    }
}

pub(crate) struct SlotAssign;
impl<E: ScriptEngine> NativeFn<E> for SlotAssign {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let slot = cx.arg(0);
        let Some(raw) = cx.owned_node(&slot)? else {
            return Ok(cx.undefined());
        };
        let list_v = cx.arg(1);
        let list = cx.value_to_string(&list_v)?;
        let nodes = parse_raw_ids(&list);
        raw.with_dom(|dom| dom.set_manual_assignment(raw.id(), nodes));
        Ok(cx.undefined())
    }
}

pub(crate) struct TakeSlotChanges;
impl<E: ScriptEngine> NativeFn<E> for TakeSlotChanges {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let ids = with_dom::<E, _>(cx, |dom| dom.take_slot_changes()).unwrap_or_default();
        let text = join_raw_ids(&ids);
        cx.make_string(&text)
    }
}

pub(crate) struct TemplateContent;
impl<E: ScriptEngine> NativeFn<E> for TemplateContent {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let template = cx.arg(0);
        let Some(raw) = cx.owned_node(&template)? else {
            return Ok(cx.make_null());
        };
        let id = raw.id();
        let fragment = with_dom::<E, _>(cx, |dom| {
            let is_template = dom
                .element_name(id)
                .is_some_and(|name| name.local.as_str() == "template");
            is_template.then(|| dom.ensure_template_contents(id))
        })
        .flatten();
        match fragment {
            Some(fragment) => reflect_pinned::<E>(cx, fragment.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct TemplateHostOf;
impl<E: ScriptEngine> NativeFn<E> for TemplateHostOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let fragment = cx.arg(0);
        let Some(raw) = cx.owned_node(&fragment)? else {
            return Ok(cx.make_null());
        };
        let found = raw.with_dom(|dom| dom.template_host_of(raw.id()));
        match found {
            Some(template) => reflect_pinned::<E>(cx, template.raw()),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct TemplateOwnerDocument;
impl<E: ScriptEngine> NativeFn<E> for TemplateOwnerDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let found = match cx.owned_node(&node)? {
            Some(owned) => Some(owned.with_dom(|dom| dom.template_owner_document())),
            None => with_dom::<E, _>(cx, |dom| dom.template_owner_document()),
        };
        match found {
            Some(id) => reflect_pinned::<E>(cx, id.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct RealizeDeclarativeShadow;
impl<E: ScriptEngine> NativeFn<E> for RealizeDeclarativeShadow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(raw) = cx.owned_node(&node)? else {
            return cx.make_string("0");
        };
        let count = raw.with_dom(|dom| dom.realize_declarative_shadow_roots(raw.id()).len());
        cx.make_string(&count.to_string())
    }
}

pub(crate) struct GetHtmlWithShadow;
impl<E: ScriptEngine> NativeFn<E> for GetHtmlWithShadow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(raw) = cx.owned_node(&node)? else {
            return cx.make_string("");
        };
        let include_v = cx.arg(1);
        let mut options = super::registries::markup_options::<E>(cx, 2)?;
        options.serializable_shadow_roots = cx.value_to_string(&include_v)? == "1";
        for index in 3.. {
            let root = cx.arg(index);
            let Some(root) = cx.owned_node(&root)? else {
                break;
            };
            options.shadow_roots.push(root.id());
        }
        let html = raw.with_dom(|dom| dom.inner_html_units(raw.id(), &options));
        cx.make_dom_string(&html)
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<MayHostShadow>("__mayHostShadow", 1)?;
    engine.set_function::<AttachShadow>("__attachShadow", 6)?;
    engine.set_function::<ShadowRootOf>("__shadowRoot", 1)?;
    engine.set_function::<ShadowHostOf>("__shadowHost", 1)?;
    engine.set_function::<ShadowInitOf>("__shadowInit", 1)?;
    engine.set_function::<AssignedSlotOf>("__assignedSlot", 1)?;
    engine.set_function::<AssignedNodesOf>("__assignedNodes", 1)?;
    engine.set_function::<SlotAssign>("__slotAssign", 2)?;
    engine.set_function::<TakeSlotChanges>("__takeSlotChanges", 0)?;
    engine.set_function::<TemplateContent>("__templateContent", 1)?;
    engine.set_function::<TemplateHostOf>("__templateHost", 1)?;
    engine.set_function::<TemplateOwnerDocument>("__templateOwnerDocument", 1)?;
    engine.set_function::<RealizeDeclarativeShadow>("__realizeDeclarativeShadow", 1)?;
    engine.set_function::<GetHtmlWithShadow>("__getHTML", 4)?;
    Ok(())
}
