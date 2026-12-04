// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! DOM creation, document-structure, attribute-write, and read command sinks.

use super::*;

/// Report only whether a genuine reflector belongs to another realm's arena.
/// The bootstrap uses this to refuse adoption before detachment or metadata edits.
pub(crate) struct NodeRealmState;
impl<E: ScriptEngine> NativeFn<E> for NodeRealmState {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let value = cx.arg(0);
        let foreign = cx
            .reflector_data(&value)
            .is_some_and(|raw| super::adoption::validate(cx, raw).is_err());
        cx.make_string(if foreign { "foreign" } else { "local" })
    }
}

/// `__documentRoot()` → a reflector for the document node.
pub(crate) struct DocumentRoot;
impl<E: ScriptEngine> NativeFn<E> for DocumentRoot {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match with_dom::<E, _>(cx, |dom| dom.document()) {
            Some(root) => reflect_pinned::<E>(cx, root.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__reflectNode(rawId)` → the canonical reflector for an **already-existing**
/// node identified by its raw id (a host-side `NodeId::raw()`), pinned like any
/// node handed to script. This is the inbound counterpart to the outbound
/// node-returning natives: the host (e.g. a hit-test that yields a `NodeId`)
/// needs a JS handle for a node it found in Rust, with no DOM query to reach it.
/// `null` if the argument is not a parseable raw id. Paired in the bootstrap with
/// `wrapNode(...)` and exposed to the host through `__dispatchHostEvent`.
pub(crate) struct ReflectNode;
impl<E: ScriptEngine> NativeFn<E> for ReflectNode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        match cx.value_to_string(&a0)?.parse::<u64>() {
            Ok(raw)
                if with_dom::<E, _>(cx, |dom| dom.is_live(NodeId::from_raw(raw))) == Some(true) =>
            {
                reflect_pinned::<E>(cx, raw)
            },
            Ok(_) => Ok(cx.make_null()),
            Err(_) => Ok(cx.make_null()),
        }
    }
}

/// `__createElement(tag)` → a reflector for the new (unparented) element.
pub(crate) struct CreateElement;
impl<E: ScriptEngine> NativeFn<E> for CreateElement {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let tag = cx.key_from_value(&arg)?;
        let mode = cx.arg(1);
        let html = cx.key_from_value(&mode)? != "false";
        let name = if html {
            html_qual(&tag)
        } else {
            attr_qual(&tag)
        };
        match with_dom::<E, _>(cx, |dom| dom.create_element_key(name)) {
            Some(id) => reflect_pinned::<E>(cx, id.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__createTextNode(data)` → a reflector for the new (unparented) text node.
pub(crate) struct CreateTextNode;
impl<E: ScriptEngine> NativeFn<E> for CreateTextNode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let data = genet_scripted_dom::CharacterData::from_units(cx.value_to_dom_string(&arg)?);
        match with_dom::<E, _>(cx, |dom| dom.create_text_data(data)) {
            Some(id) => reflect_pinned::<E>(cx, id.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__appendChild(parent, child)` — both reflectors.
pub(crate) struct AppendChild;
impl<E: ScriptEngine> NativeFn<E> for AppendChild {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let parent = cx.arg(0);
        let child = cx.arg(1);
        if let (Some(p), Some(c)) = (cx.owned_node(&parent)?, cx.owned_node(&child)?) {
            super::adoption::require_same_owner(cx, &[&p, &c])?;
            with_dom::<E, _>(cx, |dom| dom.append_child(p.id(), c.id()));
            super::root_connected_subtree::<E>(cx, c.id());
        }
        Ok(cx.undefined())
    }
}

/// Write by qualified name for `setAttribute()` or by null-namespace local name
/// for an internal content-attribute setter. Returns the updated namespace.
pub(crate) struct SetAttribute<const BY_QUALIFIED_NAME: bool>;
impl<E: ScriptEngine, const BY_QUALIFIED_NAME: bool> NativeFn<E>
    for SetAttribute<BY_QUALIFIED_NAME>
{
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.undefined());
        };
        let name_v = cx.arg(1);
        let value_v = cx.arg(2);
        let name = cx.key_from_value(&name_v)?;
        let value = cx.key_from_value(&value_v)?;
        let namespace = id.with_dom(|dom| {
            let node = id.id();
            let qual = if BY_QUALIFIED_NAME {
                dom.attribute_qual_name_key(node, &name)
                    .unwrap_or_else(|| attr_qual(&name))
            } else {
                attr_qual(&name)
            };
            let namespace = qual.ns.clone();
            dom.set_attribute_keys(node, qual, &value);
            namespace
        });
        if namespace.is_empty() {
            Ok(cx.make_null())
        } else {
            cx.key_to_value(namespace.as_str())
        }
    }
}

/// `__setTextContent(node, text)` — the `textContent` setter sink.
pub(crate) struct SetTextContent;
impl<E: ScriptEngine> NativeFn<E> for SetTextContent {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        let text_v = cx.arg(1);
        let text = genet_scripted_dom::CharacterData::from_units(cx.value_to_dom_string(&text_v)?);
        id.with_dom(|dom| dom.set_dom_text_content(id.id(), text));
        Ok(cx.undefined())
    }
}

/// `__getInnerHtml(node)` serializes the node's child fragment.
pub(crate) struct GetInnerHtml;
impl<E: ScriptEngine> NativeFn<E> for GetInnerHtml {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("");
        };
        let html = id.with_dom(|dom| dom.inner_html_units(id.id(), false));
        cx.make_dom_string(&html)
    }
}

/// Replace all children with an already parsed fragment from the same document.
pub(crate) struct SetInnerHtml;
impl<E: ScriptEngine> NativeFn<E> for SetInnerHtml {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let fragment = cx.arg(1);
        if let (Some(node), Some(fragment)) = (cx.owned_node(&node)?, cx.owned_node(&fragment)?) {
            super::adoption::require_same_owner(cx, &[&node, &fragment])?;
            node.with_dom(|dom| dom.replace_inner_fragment(node.id(), fragment.id()));
        }
        Ok(cx.undefined())
    }
}

/// `__getElementById(scope, id)` → a reflector for the match under `scope`, or
/// `undefined`.
pub(crate) struct GetElementById;
impl<E: ScriptEngine> NativeFn<E> for GetElementById {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let arg = cx.arg(1);
        let id = cx.key_from_value(&arg)?;
        match root.with_dom(|dom| find_by_id(dom, root.id(), &id)) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__getAttribute(element, name)` → the attribute string, or `null` if absent.
pub(crate) struct GetAttribute;
impl<E: ScriptEngine> NativeFn<E> for GetAttribute {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let name_v = cx.arg(1);
        let name = cx.key_from_value(&name_v)?;
        let value = id.with_dom(|dom| {
            // `getAttribute` matches on the **qualified** name (DOM "get an
            // attribute by name"), which for the common null-namespace case is
            // just the local name.
            let node = id.id();
            let qual = dom.attribute_qual_name_key(node, &name)?;
            dom.attribute_key(node, &qual.ns, &qual.local)
                .map(str::to_string)
        });
        match value {
            Some(s) => cx.key_to_value(&s),
            None => Ok(cx.make_null()),
        }
    }
}

/// `__qualifiedName(element)` → the element's **case-preserved** qualified name
/// (`prefix:local`), or `null` for non-elements.
///
/// The HTML uppercasing `tagName` / `nodeName` apply is deliberately *not* done
/// here: it depends on the node's current node document being an HTML document,
/// which adoption changes and which only the JS tier tracks. The bootstrap folds
/// this value; the arena only stores it.
pub(crate) struct QualifiedName;
impl<E: ScriptEngine> NativeFn<E> for QualifiedName {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let el = cx.arg(0);
        let Some(id) = cx.owned_node(&el)? else {
            return Ok(cx.make_null());
        };
        let name = id.with_dom(|dom| dom.qualified_node_name_key(id.id()).map(qualified_of));
        match name {
            Some(s) => cx.key_to_value(&s),
            None => Ok(cx.make_null()),
        }
    }
}

/// `node.textContent`: for a text/comment node its own data; for an element the
/// concatenation of all descendant text nodes, in document order (per the DOM).
fn text_content(dom: &ScriptedDom, node: NodeId) -> Vec<u16> {
    if dom.kind(node) == NodeKind::Attribute {
        return dom.attribute_node_key(node).map_or_else(Vec::new, |s| genet_scripted_dom::fragment_strings::key_units(&s));
    }
    let mut units = Vec::new();
    if let Some(data) = dom.character_data(node) {
        data.append_units_to(&mut units);
    }
    fn collect(dom: &ScriptedDom, node: NodeId, units: &mut Vec<u16>) {
        for child in dom.dom_children(node) {
            if matches!(dom.kind(child), NodeKind::Text | NodeKind::CdataSection) {
                if let Some(data) = dom.character_data(child) {
                    data.append_units_to(units);
                }
            } else {
                collect(dom, child, units);
            }
        }
    }
    collect(dom, node, &mut units);
    units
}

/// `__getTextContent(node)` → the node's text content (empty string if none).
pub(crate) struct GetTextContent;
impl<E: ScriptEngine> NativeFn<E> for GetTextContent {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return Ok(cx.make_null());
        };
        let text = id.with_dom(|dom| text_content(dom, id.id()));
        cx.make_dom_string(&text)
    }
}

/// Collect matching light-tree descendants in tree order, excluding the scope.
fn collect_matching_elements(
    dom: &ScriptedDom,
    root: NodeId,
    matches: impl Fn(&QualName) -> bool,
) -> Vec<NodeId> {
    let mut pending: Vec<_> = dom.dom_children(root).collect();
    pending.reverse();
    let mut out = Vec::new();
    while let Some(node) = pending.pop() {
        if dom.kind(node) == NodeKind::Element && dom.qualified_node_name_key(node).is_some_and(&matches) {
            out.push(node);
        }
        let start = pending.len();
        pending.extend(dom.dom_children(node));
        pending[start..].reverse();
    }
    out
}

/// Lowercase the query for HTML elements in HTML documents. All other
/// elements use the original query and case-sensitive qualified names.
fn collect_by_tag(dom: &ScriptedDom, root: NodeId, tag: &str, html: bool) -> Vec<NodeId> {
    let lower = tag.to_ascii_lowercase();
    collect_matching_elements(dom, root, |q| {
        if tag == "*" {
            return true;
        }
        let expected = if html && q.ns.as_str() == XHTML_NS {
            lower.as_str()
        } else {
            tag
        };
        match q.prefix.as_ref() {
            Some(prefix) => expected
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.strip_prefix(':'))
                .is_some_and(|local| local == q.local.as_str()),
            None => expected == q.local.as_str(),
        }
    })
}

/// Snapshot the live namespace query in one walk and pass each reflector to
/// bootstrap's append callback after releasing the arena borrow.
pub(crate) struct ElementsByTagNameNs;
impl<E: ScriptEngine> NativeFn<E> for ElementsByTagNameNs {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let namespace = cx.arg(1);
        let namespace = cx.key_from_value(&namespace)?;
        let local_name = cx.arg(2);
        let local_name = cx.key_from_value(&local_name)?;
        let nodes = root.with_dom(|dom| {
            collect_matching_elements(dom, root.id(), |q| {
                (namespace == "*" || q.ns.as_str() == namespace)
                    && (local_name == "*" || q.local.as_str() == local_name)
            })
        });
        let append = cx.arg(3);
        let mut reflectors = Vec::with_capacity(nodes.len());
        for node in nodes {
            reflectors.push(reflect_pinned::<E>(cx, node.raw() as u64)?);
        }
        let this = cx.undefined();
        for reference in reflectors {
            E::call_from_call(cx, &append, &this, &[reference])?;
        }
        Ok(cx.undefined())
    }
}

/// `__elementsByTagNameCount(scope, tag)` → how many descendant elements of `scope`
/// match. Paired with `__elementsByTagNameItem` so JS `getElementsByTagName` builds
/// the list without an array-minting primitive (re-walks per item).
pub(crate) struct ElementsByTagNameCount;
impl<E: ScriptEngine> NativeFn<E> for ElementsByTagNameCount {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return cx.make_string("0");
        };
        let tag_v = cx.arg(1);
        let tag = cx.key_from_value(&tag_v)?;
        let mode = cx.arg(2);
        let html = cx.key_from_value(&mode)? == "true";
        let n = root.with_dom(|dom| collect_by_tag(dom, root.id(), &tag, html).len());
        cx.make_string(&n.to_string())
    }
}

/// `__elementsByTagNameItem(scope, tag, i)` → the i-th matching descendant's
/// reflector, or `undefined`.
pub(crate) struct ElementsByTagNameItem;
impl<E: ScriptEngine> NativeFn<E> for ElementsByTagNameItem {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let tag_v = cx.arg(1);
        let tag = cx.key_from_value(&tag_v)?;
        let i_v = cx.arg(2);
        let i = cx
            .value_to_string(&i_v)?
            .parse::<usize>()
            .unwrap_or(usize::MAX);
        let mode = cx.arg(3);
        let html = cx.key_from_value(&mode)? == "true";
        match root.with_dom(|dom| {
            collect_by_tag(dom, root.id(), &tag, html).get(i).copied()
        })
        {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__parentNode(node)` → a reflector for the parent, or `undefined` if unparented.
/// Used by the `parentNode` getter and event propagation.
pub(crate) struct ParentNode;
impl<E: ScriptEngine> NativeFn<E> for ParentNode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return Ok(cx.undefined());
        };
        match id.with_dom(|dom| dom.parent(id.id())) {
            Some(p) => reflect_pinned::<E>(cx, p.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__documentElement(scope)` → the root element child of `scope` (the document),
/// or `undefined`.
pub(crate) struct DocumentElement;
impl<E: ScriptEngine> NativeFn<E> for DocumentElement {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        match with_dom::<E, _>(cx, |dom| first_element_child(dom, root.id())).flatten() {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

// Preserve the existing local-name lookup used by document.head/body.
fn first_by_local_tag(dom: &ScriptedDom, root: NodeId, tag: &str) -> Option<NodeId> {
    for child in dom.dom_children(root) {
        if dom
            .element_name(child)
            .is_some_and(|q| q.local.as_str().eq_ignore_ascii_case(tag))
        {
            return Some(child);
        }
        if let Some(found) = first_by_local_tag(dom, child, tag) {
            return Some(found);
        }
    }
    None
}

/// `__documentBody(scope)` → the first `<body>` under `scope`, or `undefined`.
pub(crate) struct DocumentBody;
impl<E: ScriptEngine> NativeFn<E> for DocumentBody {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        match with_dom::<E, _>(cx, |dom| {
            first_by_local_tag(dom, root.id(), "body")
        })
        .flatten()
        {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__documentHead(scope)` → the first `<head>` under `scope`, or `undefined`.
pub(crate) struct DocumentHead;
impl<E: ScriptEngine> NativeFn<E> for DocumentHead {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        match with_dom::<E, _>(cx, |dom| {
            first_by_local_tag(dom, root.id(), "head")
        })
        .flatten()
        {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__createDocument()` → a reflector for a fresh detached `Document` node (for
/// `DOMImplementation.createDocument` / `createHTMLDocument`).
pub(crate) struct CreateDocument;
impl<E: ScriptEngine> NativeFn<E> for CreateDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match with_dom::<E, _>(cx, |dom| dom.create_document()) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__createComment(data)` → a reflector for a fresh detached `Comment` node.
pub(crate) struct CreateComment;
impl<E: ScriptEngine> NativeFn<E> for CreateComment {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let data = genet_scripted_dom::CharacterData::from_units(cx.value_to_dom_string(&arg)?);
        match with_dom::<E, _>(cx, |dom| dom.create_comment_data(data)) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__createProcessingInstruction(target, data)` → a reflector for a fresh
/// detached `ProcessingInstruction` node.
pub(crate) struct CreateProcessingInstruction;
impl<E: ScriptEngine> NativeFn<E> for CreateProcessingInstruction {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let target_value = cx.arg(0);
        let target = cx.value_to_string(&target_value)?;
        let data_value = cx.arg(1);
        let data =
            genet_scripted_dom::CharacterData::from_units(cx.value_to_dom_string(&data_value)?);
        match with_dom::<E, _>(cx, |dom| {
            dom.create_processing_instruction_data(&target, data)
        }) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__createFragment()` → a reflector for a fresh detached `DocumentFragment`.
pub(crate) struct CreateFragment;
impl<E: ScriptEngine> NativeFn<E> for CreateFragment {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match with_dom::<E, _>(cx, |dom| dom.create_fragment()) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__nodeRawId(node)` → the reflector's raw `NodeId` as a decimal string, or
/// `""` for a non-reflector. The reverse of `__reflectNode`: a host bridge that
/// hands a node *back* to Rust (the testdriver Actions element origin, for one)
/// carries this id, since the reflector itself is JS-opaque.
pub(crate) struct NodeRawId;
impl<E: ScriptEngine> NativeFn<E> for NodeRawId {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        match cx.owned_node(&node)? {
            Some(id) => cx.make_string(&id.raw().to_string()),
            None => cx.make_string(""),
        }
    }
}

/// `__nodeType(node)` → the DOM `nodeType` integer (as a string): 1 element,
/// 3 text, 8 comment, 9 document, 10 doctype, 7 processing-instruction. Drives the
/// JS `Element` / `Text` prototype split in `wrapNode`.
pub(crate) struct NodeType;
impl<E: ScriptEngine> NativeFn<E> for NodeType {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("0");
        };
        let n = id.with_dom(|dom| match dom.kind(id.id()) {
            NodeKind::Element => 1,
            NodeKind::Attribute => 2,
            NodeKind::Text => 3,
            NodeKind::CdataSection => 4,
            NodeKind::ProcessingInstruction => 7,
            NodeKind::Comment => 8,
            NodeKind::Document => 9,
            NodeKind::Doctype => 10,
            // A ShadowRoot is a DocumentFragment subtype: nodeType 11.
            NodeKind::DocumentFragment | NodeKind::ShadowRoot => 11,
        });
        cx.make_string(&n.to_string())
    }
}

/// `__createCDATASection(data)` → a reflector for a fresh detached
/// `CDATASection`. The HTML-document rejection is the caller's (DOM says
/// `createCDATASection` throws `NotSupportedError` on an HTML document).
pub(crate) struct CreateCdataSection;
impl<E: ScriptEngine> NativeFn<E> for CreateCdataSection {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let arg = cx.arg(0);
        let data = genet_scripted_dom::CharacterData::from_units(cx.value_to_dom_string(&arg)?);
        match with_dom::<E, _>(cx, |dom| dom.create_cdata_section_data(data)) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__createDoctype(name, publicId, systemId)` → a reflector for a fresh detached
/// `DocumentType`.
pub(crate) struct CreateDoctype;
impl<E: ScriptEngine> NativeFn<E> for CreateDoctype {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let name_v = cx.arg(0);
        let public_v = cx.arg(1);
        let system_v = cx.arg(2);
        let name = cx.value_to_string(&name_v)?;
        let public_id = cx.value_to_string(&public_v)?;
        let system_id = cx.value_to_string(&system_v)?;
        match with_dom::<E, _>(cx, |dom| dom.create_doctype(&name, &public_id, &system_id)) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__doctypeField(node, which)` → `"name"` / `"publicId"` / `"systemId"` of a
/// doctype node, or `null` for anything else.
pub(crate) struct DoctypeField;
impl<E: ScriptEngine> NativeFn<E> for DoctypeField {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return Ok(cx.make_null());
        };
        let which_v = cx.arg(1);
        let which = cx.value_to_string(&which_v)?;
        let value = id.with_dom(|dom| {
            dom.doctype_data(id.id()).map(|d| match which.as_str() {
                "publicId" => d.public_id.to_string(),
                "systemId" => d.system_id.to_string(),
                _ => d.name.to_string(),
            })
        });
        match value {
            Some(s) => cx.make_string(&s),
            None => Ok(cx.make_null()),
        }
    }
}

/// `__documentDoctype(document)` → the document's doctype child, or `undefined`.
pub(crate) struct DocumentDoctype;
impl<E: ScriptEngine> NativeFn<E> for DocumentDoctype {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        match with_dom::<E, _>(cx, |dom| {
            dom.dom_children(root.id())
                .find(|&c| dom.kind(c) == NodeKind::Doctype)
        })
        .flatten()
        {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

/// `__documentCompatMode(document)` → `"BackCompat"` for a document in quirks
/// mode, else `"CSS1Compat"`.
pub(crate) struct DocumentCompatMode;
impl<E: ScriptEngine> NativeFn<E> for DocumentCompatMode {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let quirks = match cx.owned_node(&scope)? {
            Some(document) => with_dom::<E, _>(cx, |dom| {
                dom.quirks_mode_of(document.id()) == QuirksMode::Quirks
            })
            .unwrap_or(false),
            None => false,
        };
        cx.make_string(if quirks { "BackCompat" } else { "CSS1Compat" })
    }
}

/// `__getOuterHtml(node)` serializes the node itself and its subtree.
pub(crate) struct GetOuterHtml;
impl<E: ScriptEngine> NativeFn<E> for GetOuterHtml {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("");
        };
        let html = id.with_dom(|dom| dom.outer_html_units(id.id()));
        cx.make_dom_string(&html)
    }
}

/// `__parseDocument(source, kind)` → a reflector for a **new** `Document` in the
/// same arena, built by the HTML parser (`kind == "html"`) or the XML parser
/// (anything else) — the `DOMParser.parseFromString` sink. Returns `undefined`
/// for malformed XML. The caller selects the DOMParser or XHR error result.
pub(crate) struct ParseDocument;
impl<E: ScriptEngine> NativeFn<E> for ParseDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let source_v = cx.arg(0);
        let kind_v = cx.arg(1);
        let source = cx.value_to_string(&source_v)?;
        let kind = cx.value_to_string(&kind_v)?;
        let parsed = if kind == "html" {
            genet_static_dom::StaticDocument::parse(&source)
        } else {
            let Some(parsed) = genet_static_dom::StaticDocument::parse_xml_checked(&source) else {
                return Ok(cx.undefined());
            };
            parsed
        };
        if parsed.document_element().is_none() {
            return Ok(cx.undefined());
        }
        // A `DOMParser` document has no browsing context, so its scripts are
        // already started and can never run, here or after being adopted.
        match with_host_state::<E, _>(cx, |host| {
            let doc = host.dom.create_document();
            clone_into(&parsed, parsed.document(), &mut host.dom, doc);
            markup_insertion::mark_subtree_scripts_started(host, doc);
            doc
        }) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}
