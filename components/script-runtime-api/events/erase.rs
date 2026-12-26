use genet_events::Owner;
use layout_dom_api::LayoutDom;

use super::*;
use crate::OwnerResolvedCx as _;

pub(super) struct EraseListeners;

impl<E: ScriptEngine> NativeFn<E> for EraseListeners {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let (Some(target), Some(registry)) = (target_arg(cx, 0)?, registry(cx)) {
            registry.borrow_mut().drop_owner(target, Owner::SCRIPT);
            let agent = current_host(cx).and_then(|host| host.borrow().agent.upgrade());
            if let Some(agent) = agent {
                for bindings in agent.borrow_mut().script_bindings.values_mut() {
                    bindings.forget_script_target(target);
                }
            }
        }
        Ok(cx.undefined())
    }
}

pub(super) struct ListenerNodes;

impl<E: ScriptEngine> NativeFn<E> for ListenerNodes {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let document = cx.arg(0);
        let document = cx.owned_node(&document)?;
        let nodes = registry(cx).map(|registry| registry.borrow().nodes_of(Owner::SCRIPT));
        let found = document.zip(nodes).map(|(document, nodes)| {
            document.with_host(|host| {
                let dom = &host.dom;
                nodes
                    .into_iter()
                    .filter(|&node| dom.is_live(node) && dom.tree_root(node) == Some(document.id()))
                    .map(|node| node.raw().to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            })
        });
        cx.make_string(&found.unwrap_or_default())
    }
}
