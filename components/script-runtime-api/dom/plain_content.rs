use genet_scripted_dom::CharacterData;

use super::markup_insertion::mark_fragment_scripts;
use super::plain_moves::{any_inside, in_main_document, is_frame, local_host, local_node, mutation_steps};
use super::*;
use crate::scripts::facts::is_script;
use crate::{HostState, SharedHost};

fn takes_plain_content(host: &HostState, node: NodeId, known: bool) -> bool {
    let dom = &host.dom;
    dom.kind(node) == NodeKind::Element
        && in_main_document(dom, node, known)
        && !is_script(dom, node)
        && (!dom.has_frame_elements() || !any_inside(dom, node, |inside| is_frame(dom, inside)))
}

fn receiver<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
) -> Result<Option<(SharedHost, NodeId, String)>, E::Error> {
    let (node, mode) = (cx.arg(0), cx.arg(2));
    let Some(host) = local_host::<E>(cx) else {
        return Ok(None);
    };
    let Some(node) = local_node::<E>(cx, &host, &node) else {
        return Ok(None);
    };
    let mode = cx.value_to_string(&mode)?;
    let plain = takes_plain_content(&host.borrow(), node, !mode.contains('p'));
    Ok(plain.then_some((host, node, mode)))
}

fn put(host: &mut HostState, change: impl FnOnce(&mut ScriptedDom)) {
    host.settle_document_base();
    change(&mut host.dom);
    host.settle_document_base();
}

pub(crate) struct PlainText;
impl<E: ScriptEngine> NativeFn<E> for PlainText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some((host, node, _)) = receiver::<E>(cx)? else {
            return Ok(cx.make_null());
        };
        let text = cx.arg(1);
        let text = CharacterData::from_units(cx.value_to_dom_string(&text)?);
        let mut host = host.borrow_mut();
        put(&mut host, |dom| dom.set_dom_text_content(node, text));
        if mutation_steps(&host, node) {
            cx.make_string("m")
        } else {
            Ok(cx.undefined())
        }
    }
}

pub(crate) struct PlainMarkup;
impl<E: ScriptEngine> NativeFn<E> for PlainMarkup {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some((host, node, mode)) = receiver::<E>(cx)? else {
            return Ok(cx.make_null());
        };
        let source = cx.arg(1);
        let source = cx.value_to_dom_string(&source)?;
        let mut host = host.borrow_mut();
        let quirks_mode = host.dom.quirks_mode_of(host.dom.document());
        let scripting = mode.contains('s');
        let Some(parsed) = host
            .dom
            .parse_dom_fragment(node, &source, quirks_mode, true, scripting)
        else {
            return Ok(cx.make_null());
        };
        let registry = host.dom.registry(node);
        host.dom.inherit_registries(parsed.root, registry);
        mark_fragment_scripts(&mut host, parsed.root, false);
        host.markup.already_started.extend(parsed.open_script);
        put(&mut host, |dom| dom.replace_inner_fragment(node, parsed.root));
        let mutation = mutation_steps(&host, node);
        let frames = host.dom.has_frame_elements()
            && any_inside(&host.dom, node, |inside| is_frame(&host.dom, inside));
        let handlers = host.dom.has_handler_attribute_changes();
        if !(mutation || frames || handlers) {
            return Ok(cx.undefined());
        }
        let mark = |due: bool, letter: char| if due { letter } else { '-' };
        cx.make_string(&String::from_iter([
            mark(mutation, 'm'),
            mark(frames, 'f'),
            mark(handlers, 'h'),
        ]))
    }
}
