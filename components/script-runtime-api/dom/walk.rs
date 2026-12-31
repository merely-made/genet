use super::plain_moves::node_type_number;
use super::*;

fn after(dom: &ScriptedDom, node: NodeId, root: NodeId, is_deep: bool) -> Option<NodeId> {
    if is_deep {
        if let Some(child) = dom.dom_children(node).next() {
            return Some(child);
        }
    }
    let mut at = node;
    while at != root {
        if let Some(next) = dom.next_sibling(at) {
            return Some(next);
        }
        at = dom.parent(at)?;
    }
    None
}

fn before(dom: &ScriptedDom, node: NodeId, root: NodeId) -> Option<NodeId> {
    if node == root {
        return None;
    }
    let Some(mut at) = dom.prev_sibling(node) else {
        return dom.parent(node);
    };
    while let Some(last) = dom.dom_children(at).last() {
        at = last;
    }
    Some(at)
}

fn is_shown(dom: &ScriptedDom, node: NodeId, show: u32) -> bool {
    show & (1 << (node_type_number(dom.kind(node)) - 1)) != 0
}

pub(super) struct Walk;
impl<E: ScriptEngine> NativeFn<E> for Walk {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (from, root, show, how) = (cx.arg(0), cx.arg(1), cx.arg(2), cx.arg(3));
        let (Some(from), Some(root)) = (cx.owned_node(&from)?, cx.reflector_data(&root)) else {
            return Ok(cx.make_null());
        };
        let root = NodeId::from_raw(root);
        let show = cx.value_to_number(&show)? as i64 as u32;
        let how = cx.value_to_string(&how)?;
        let found = from.with_dom(|dom| {
            let mut at = from.id();
            let mut is_deep = how == "n";
            loop {
                at = match how.as_str() {
                    "p" => before(dom, at, root)?,
                    _ => after(dom, at, root, is_deep)?,
                };
                if is_shown(dom, at, show) {
                    return Some(at);
                }
                is_deep = true;
            }
        });
        match found {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}
