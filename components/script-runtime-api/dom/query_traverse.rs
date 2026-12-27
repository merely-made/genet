use super::*;
use crate::selector::PageStates;
use layout_dom_api::PageFocus;

/// What the page has focused, when `selector` asks for it, and where its address points.
pub(super) fn states_for(selector: &str, host: &HostState) -> PageStates<NodeId> {
    let asks = selector
        .as_bytes()
        .windows(6)
        .any(|part| part.eq_ignore_ascii_case(b":focus"));
    PageStates {
        focus: if asks {
            host.page_focus()
        } else {
            PageFocus::default()
        },
        target: host.target_node,
    }
}

pub(crate) struct RemoveAttribute;
impl<E: ScriptEngine> NativeFn<E> for RemoveAttribute {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.undefined());
        };
        let name_v = cx.arg(1);
        let name = cx.key_from_value(&name_v)?;
        id.with_dom(|dom| {
            let node = id.id();
            if let Some(qual) = dom.attribute_qual_name_key(node, &name) {
                dom.remove_attribute_keys(node, &qual);
            }
        });
        Ok(cx.undefined())
    }
}

pub(crate) struct Matches;
impl<E: ScriptEngine> NativeFn<E> for Matches {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let sel_v = cx.arg(1);
        let sel = String::from_utf16_lossy(&cx.value_to_dom_string(&sel_v)?);
        let selectors = match crate::selector::parse(&sel) {
            Ok(selectors) => selectors,
            Err(error) => return cx.make_string(&format!("syntax:{error}")),
        };
        let Some(id) = cx.owned_node(&el)? else {
            return cx.make_string("false");
        };
        let html_v = cx.arg(2);
        let html = cx.value_to_string(&html_v)? == "true";
        let matched = id.with_host(|host| {
            crate::selector::matches(
                &selectors,
                &host.dom,
                &states_for(&sel, host),
                id.id(),
                html,
            )
        });
        cx.make_string(if matched { "true" } else { "false" })
    }
}

pub(crate) struct QuerySelector;
impl<E: ScriptEngine> NativeFn<E> for QuerySelector {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let sel_v = cx.arg(1);
        let sel = String::from_utf16_lossy(&cx.value_to_dom_string(&sel_v)?);
        let selectors = match crate::selector::parse(&sel) {
            Ok(selectors) => selectors,
            Err(error) => return cx.make_string(&format!("syntax:{error}")),
        };
        let Some(id) = cx.owned_node(&scope)? else {
            return Ok(cx.make_null());
        };
        let html_v = cx.arg(2);
        let html = cx.value_to_string(&html_v)? == "true";
        match id.with_host(|host| {
            crate::selector::query_first(
                &selectors,
                &host.dom,
                &states_for(&sel, host),
                id.id(),
                html,
            )
        }) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct QuerySelectorAll;
impl<E: ScriptEngine> NativeFn<E> for QuerySelectorAll {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let sel_v = cx.arg(1);
        let sel = String::from_utf16_lossy(&cx.value_to_dom_string(&sel_v)?);
        let selectors = match crate::selector::parse(&sel) {
            Ok(selectors) => selectors,
            Err(error) => return cx.make_string(&format!("syntax:{error}")),
        };
        let Some(id) = cx.owned_node(&scope)? else {
            return cx.make_string("ok");
        };
        let html_v = cx.arg(2);
        let html = cx.value_to_string(&html_v)? == "true";
        let append = cx.arg(3);
        let nodes = id.with_host(|host| {
            let states = states_for(&sel, host);
            crate::selector::query_all(&selectors, &host.dom, &states, id.id(), html)
        });
        let mut reflectors = Vec::with_capacity(nodes.len());
        for node in nodes {
            reflectors.push(reflect_pinned::<E>(cx, node.raw() as u64)?);
        }
        let this = cx.undefined();
        for reference in reflectors {
            E::call_from_call(cx, &append, &this, &[reference])?;
        }
        cx.make_string("ok")
    }
}

pub(crate) struct FirstChild;
impl<E: ScriptEngine> NativeFn<E> for FirstChild {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        child_at::<E>(cx, |dom, node| dom.dom_children(node).next())
    }
}

pub(crate) struct LastChild;
impl<E: ScriptEngine> NativeFn<E> for LastChild {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        child_at::<E>(cx, |dom, node| dom.dom_children(node).last())
    }
}

pub(crate) struct NextSibling;
impl<E: ScriptEngine> NativeFn<E> for NextSibling {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        child_at::<E>(cx, |dom, node| dom.next_sibling(node))
    }
}

pub(crate) struct PrevSibling;
impl<E: ScriptEngine> NativeFn<E> for PrevSibling {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        child_at::<E>(cx, |dom, node| dom.prev_sibling(node))
    }
}

fn child_at<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    pick: impl FnOnce(&ScriptedDom, NodeId) -> Option<NodeId>,
) -> Result<E::Value, E::Error> {
    let node = cx.arg(0);
    let Some(id) = cx.owned_node(&node)? else {
        return Ok(cx.undefined());
    };
    match id.with_dom(|dom| pick(dom, id.id())) {
        Some(n) => reflect_pinned::<E>(cx, n.raw() as u64),
        None => Ok(cx.undefined()),
    }
}

pub(crate) struct ChildNodesCount;
impl<E: ScriptEngine> NativeFn<E> for ChildNodesCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("0");
        };
        let n = id.with_dom(|dom| dom.dom_children(id.id()).count());
        cx.make_string(&n.to_string())
    }
}

pub(crate) struct ChildNodesItem;
impl<E: ScriptEngine> NativeFn<E> for ChildNodesItem {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let i_v = cx.arg(1);
        let i = cx
            .value_to_string(&i_v)?
            .parse::<usize>()
            .unwrap_or(usize::MAX);
        match id.with_dom(|dom| dom.dom_children(id.id()).nth(i)) {
            Some(n) => reflect_pinned::<E>(cx, n.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

pub(crate) struct NodeName;
impl<E: ScriptEngine> NativeFn<E> for NodeName {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("");
        };
        let name = id.with_dom(|dom| {
            let n = id.id();
            match dom.kind(n) {
                NodeKind::Element | NodeKind::Attribute => dom
                    .qualified_node_name_key(n)
                    .map(qualified_of)
                    .unwrap_or_default(),
                NodeKind::Text => "#text".to_string(),
                NodeKind::Comment => "#comment".to_string(),
                NodeKind::Document => "#document".to_string(),
                NodeKind::CdataSection => "#cdata-section".to_string(),
                NodeKind::Doctype => dom.character_data(n).map_or_else(|| "html".to_owned(), |v| v.key().into_owned()),
                NodeKind::ProcessingInstruction => dom
                    .qualified_node_name_key(n)
                    .map(|q| q.local.as_str().to_string())
                    .unwrap_or_default(),
                NodeKind::DocumentFragment | NodeKind::ShadowRoot => {
                    "#document-fragment".to_string()
                },
            }
        });
        cx.key_to_value(&name)
    }
}

pub(crate) struct NodeValue;
impl<E: ScriptEngine> NativeFn<E> for NodeValue {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return Ok(cx.make_null());
        };
        let value = id.with_dom(|dom| {
            let n = id.id();
            match dom.kind(n) {
                NodeKind::Attribute => dom.attribute_node_key(n).map(|s|s.into_owned()),
                NodeKind::Text
                | NodeKind::Comment
                | NodeKind::CdataSection
                | NodeKind::ProcessingInstruction => dom.character_data(n).map(|s|s.key().into_owned()),
                _ => None,
            }
        });
        match value {
            Some(s) => cx.key_to_value(&s),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct RemoveChild;
impl<E: ScriptEngine> NativeFn<E> for RemoveChild {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let parent = cx.arg(0);
        let child = cx.arg(1);
        if let (Some(p), Some(c)) = (cx.owned_node(&parent)?, cx.owned_node(&child)?) {
            super::adoption::require_same_owner(cx, &[&p, &c])?;
            c.with_dom(|dom| dom.remove_child(c.id()));
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct InsertBefore;
impl<E: ScriptEngine> NativeFn<E> for InsertBefore {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let parent = cx.arg(0);
        let node = cx.arg(1);
        let reference = cx.arg(2);
        if let (Some(p), Some(n)) = (cx.owned_node(&parent)?, cx.owned_node(&node)?) {
            let r = cx.owned_node(&reference)?;
            let mut ids = vec![&p, &n];
            if let Some(reference) = r.as_ref() {
                ids.push(reference);
            }
            super::adoption::require_same_owner(cx, &ids)?;
            let reference = r.as_ref().map(super::adoption::OwnedNode::id);
            p.with_dom(|dom| dom.insert_before(p.id(), n.id(), reference));
            super::root_connected_subtree::<E>(cx, n.id());
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct MoveBefore;
impl<E: ScriptEngine> NativeFn<E> for MoveBefore {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let parent = cx.arg(0);
        let node = cx.arg(1);
        let reference = cx.arg(2);
        if let (Some(p), Some(n)) = (cx.owned_node(&parent)?, cx.owned_node(&node)?) {
            let r = cx.owned_node(&reference)?;
            let mut ids = vec![&p, &n];
            if let Some(reference) = r.as_ref() {
                ids.push(reference);
            }
            super::adoption::require_same_owner(cx, &ids)?;
            let reference = r.as_ref().map(super::adoption::OwnedNode::id);
            p.with_dom(|dom| dom.move_before(p.id(), n.id(), reference));
            super::root_connected_subtree::<E>(cx, n.id());
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct LocalNameOf;
impl<E: ScriptEngine> NativeFn<E> for LocalNameOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let name = id.with_dom(|dom| {
            dom.qualified_node_name_key(id.id())
                .map(|q| q.local.as_str().to_string())
        });
        match name {
            Some(s) => cx.key_to_value(&s),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct NamespaceUri;
impl<E: ScriptEngine> NativeFn<E> for NamespaceUri {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let ns = id.with_dom(|dom| {
            dom.qualified_node_name_key(id.id())
                .map(|q| q.ns.as_str().to_string())
        });
        match ns {
            Some(s) if !s.is_empty() => cx.key_to_value(&s),
            _ => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct PrefixOf;
impl<E: ScriptEngine> NativeFn<E> for PrefixOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let prefix = id.with_dom(|dom| {
            dom.qualified_node_name_key(id.id())
                .and_then(|q| q.prefix.as_ref().map(|p| p.as_str().to_string()))
        });
        match prefix {
            Some(s) => cx.key_to_value(&s),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct CreateElementNS;
impl<E: ScriptEngine> NativeFn<E> for CreateElementNS {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let ns_v = cx.arg(0);
        let qname_v = cx.arg(1);
        let ns = cx.key_from_value(&ns_v)?;
        let qname = cx.key_from_value(&qname_v)?;
        let (prefix, local) = match qname.split_once(':') {
            Some((p, l)) => (Some(Prefix::from(p)), l.to_string()),
            None => (None, qname),
        };
        let qual = QualName::new(
            prefix,
            Namespace::from(ns.as_str()),
            LocalName::from(local.as_str()),
        );
        let is_value = super::custom_elements::is_argument::<E>(cx, 2)?;
        let create = |dom: &mut ScriptedDom| {
            super::custom_elements::create_named(dom, qual, is_value.as_deref())
        };
        match with_dom::<E, _>(cx, create) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

pub(crate) struct AttributeNames;
impl<E: ScriptEngine> NativeFn<E> for AttributeNames {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return cx.make_string("");
        };
        let names = id.with_dom(|dom| {
            dom.attribute_keys(id.id())
                .map(|a| a.name.local.as_str().to_string())
                .collect::<Vec<_>>()
                .join(" ")
        });
        cx.key_to_value(&names)
    }
}

pub(crate) struct SetAttributeNS;
impl<E: ScriptEngine> NativeFn<E> for SetAttributeNS {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.undefined());
        };
        let ns_v = cx.arg(1);
        let qname_v = cx.arg(2);
        let value_v = cx.arg(3);
        let ns = cx.key_from_value(&ns_v)?;
        let qname = cx.key_from_value(&qname_v)?;
        let value = cx.key_from_value(&value_v)?;
        id.with_dom(|dom| dom.set_attribute_keys(id.id(), ns_attr_qual(&ns, &qname), &value));
        Ok(cx.undefined())
    }
}

pub(crate) struct GetAttributeNS;
impl<E: ScriptEngine> NativeFn<E> for GetAttributeNS {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let ns_v = cx.arg(1);
        let local_v = cx.arg(2);
        let ns = cx.key_from_value(&ns_v)?;
        let local = cx.key_from_value(&local_v)?;
        let value = id.with_dom(|dom| {
            dom.attribute_key(
                id.id(),
                &Namespace::from(ns.as_str()),
                &LocalName::from(local.as_str()),
            )
            .map(str::to_string)
        });
        match value {
            Some(s) => cx.key_to_value(&s),
            None => Ok(cx.make_null()),
        }
    }
}

pub(crate) struct RemoveAttributeNS;
impl<E: ScriptEngine> NativeFn<E> for RemoveAttributeNS {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.undefined());
        };
        let ns_v = cx.arg(1);
        let local_v = cx.arg(2);
        let ns = cx.key_from_value(&ns_v)?;
        let local = cx.key_from_value(&local_v)?;
        id.with_dom(|dom| {
            dom.remove_attribute_keys(
                id.id(),
                &QualName::new(
                    None,
                    Namespace::from(ns.as_str()),
                    LocalName::from(local.as_str()),
                ),
            )
        });
        Ok(cx.undefined())
    }
}
