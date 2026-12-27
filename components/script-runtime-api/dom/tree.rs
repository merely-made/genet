use super::*;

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

pub(crate) struct DocumentRoot;
impl<E: ScriptEngine> NativeFn<E> for DocumentRoot {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match with_dom::<E, _>(cx, |dom| dom.document()) {
            Some(root) => reflect_pinned::<E>(cx, root.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

use crate::{DocumentFormat, MarkupSyntax};

pub(crate) struct DocumentContentType;
impl<E: ScriptEngine> NativeFn<E> for DocumentContentType {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let format = format_of::<E>(cx)?;
        cx.make_string(&format.content_type)
    }
}

pub(crate) struct DocumentSyntax;
impl<E: ScriptEngine> NativeFn<E> for DocumentSyntax {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let format = format_of::<E>(cx)?;
        cx.make_string(if format.is_html() { "html" } else { "xml" })
    }
}

fn format_of<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<DocumentFormat, E::Error> {
    let document = cx.arg(0);
    let document = cx.owned_node(&document)?;
    Ok(document.map_or_else(DocumentFormat::default, |document| {
        document.with_dom(|dom| dom.document_format(document.id()))
    }))
}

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
        let is_value = super::custom_elements::is_argument::<E>(cx, 2)?;
        let create = |dom: &mut ScriptedDom| {
            super::custom_elements::create_named(dom, name, is_value.as_deref())
        };
        match with_dom::<E, _>(cx, create) {
            Some(id) => reflect_pinned::<E>(cx, id.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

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

pub(crate) struct GetInnerHtml;
impl<E: ScriptEngine> NativeFn<E> for GetInnerHtml {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("");
        };
        let options = super::registries::markup_options::<E>(cx, 1)?;
        let html = id.with_dom(|dom| dom.inner_html_units(id.id(), &options));
        cx.make_dom_string(&html)
    }
}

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

pub(crate) struct GetElementById;
impl<E: ScriptEngine> NativeFn<E> for GetElementById {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let arg = cx.arg(1);
        let id = cx.key_from_value(&arg)?;
        match root.with_dom(|dom| dom.element_by_id(root.id(), &id)) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

fn named_elements<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Vec<NodeId>, E::Error> {
    let scope = cx.arg(0);
    let key = cx.arg(1);
    let key = cx.key_from_value(&key)?;
    Ok(cx.owned_node(&scope)?.map_or_else(Vec::new, |root| {
        root.with_dom(|dom| dom.named_elements(root.id(), &key))
    }))
}

pub(crate) struct NamedElement;
impl<E: ScriptEngine> NativeFn<E> for NamedElement {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match named_elements::<E>(cx)?.as_slice() {
            [] => Ok(cx.undefined()),
            [only] => reflect_pinned::<E>(cx, only.raw()),
            _ => cx.make_string("several"),
        }
    }
}

pub(crate) struct NamedElements;
impl<E: ScriptEngine> NativeFn<E> for NamedElements {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let nodes = named_elements::<E>(cx)?;
        let append = cx.arg(2);
        append_each::<E>(cx, nodes, &append)
    }
}

pub(crate) struct HasFrameElements;
impl<E: ScriptEngine> NativeFn<E> for HasFrameElements {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let held = cx
            .owned_node(&scope)?
            .is_some_and(|root| root.with_dom(|dom| dom.has_frame_elements()));
        if held {
            Ok(cx.make_null())
        } else {
            Ok(cx.undefined())
        }
    }
}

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

fn collect_elements(
    dom: &ScriptedDom,
    root: NodeId,
    matches: impl Fn(NodeId) -> bool,
) -> Vec<NodeId> {
    let mut pending: Vec<_> = dom.dom_children(root).collect();
    pending.reverse();
    let mut out = Vec::new();
    while let Some(node) = pending.pop() {
        if dom.kind(node) == NodeKind::Element && matches(node) {
            out.push(node);
        }
        let start = pending.len();
        pending.extend(dom.dom_children(node));
        pending[start..].reverse();
    }
    out
}

fn collect_matching_elements(
    dom: &ScriptedDom,
    root: NodeId,
    matches: impl Fn(&QualName) -> bool,
) -> Vec<NodeId> {
    collect_elements(dom, root, |node| {
        dom.qualified_node_name_key(node).is_some_and(&matches)
    })
}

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

fn collect_by_class(dom: &ScriptedDom, root: NodeId, wanted: &str, quirks: bool) -> Vec<NodeId> {
    let wanted: Vec<_> = wanted.split_ascii_whitespace().collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let class = QualName::new(None, Namespace::from(""), LocalName::from("class"));
    let same = |a: &str, b: &str| if quirks { a.eq_ignore_ascii_case(b) } else { a == b };
    collect_elements(dom, root, |node| {
        dom.attribute_key(node, &class.ns, &class.local)
            .is_some_and(|value| {
                wanted.iter().all(|wanted| {
                    value
                        .split_ascii_whitespace()
                        .any(|name| same(name, wanted))
                })
            })
    })
}

pub(super) fn append_each<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    nodes: Vec<NodeId>,
    append: &E::Value,
) -> Result<E::Value, E::Error> {
    let mut reflectors = Vec::with_capacity(nodes.len());
    for node in nodes {
        reflectors.push(reflect_pinned::<E>(cx, node.raw() as u64)?);
    }
    let this = cx.undefined();
    for reference in reflectors {
        E::call_from_call(cx, append, &this, &[reference])?;
    }
    Ok(cx.undefined())
}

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
        append_each::<E>(cx, nodes, &append)
    }
}

pub(crate) struct ElementsByTagName;
impl<E: ScriptEngine> NativeFn<E> for ElementsByTagName {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let tag = cx.arg(1);
        let tag = cx.key_from_value(&tag)?;
        let mode = cx.arg(2);
        let html = cx.key_from_value(&mode)? == "true";
        let nodes = root.with_dom(|dom| collect_by_tag(dom, root.id(), &tag, html));
        let append = cx.arg(3);
        append_each::<E>(cx, nodes, &append)
    }
}

pub(crate) struct ElementsByClassName;
impl<E: ScriptEngine> NativeFn<E> for ElementsByClassName {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let names = cx.arg(1);
        let names = cx.key_from_value(&names)?;
        let mode = cx.arg(2);
        let quirks = cx.key_from_value(&mode)? == "true";
        let nodes = root.with_dom(|dom| collect_by_class(dom, root.id(), &names, quirks));
        let append = cx.arg(3);
        append_each::<E>(cx, nodes, &append)
    }
}

pub(crate) struct ChildElements;
impl<E: ScriptEngine> NativeFn<E> for ChildElements {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(parent) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let which = cx.arg(1);
        let which = cx.key_from_value(&which)?;
        let nodes = parent.with_dom(|dom| {
            let mut elements = dom
                .dom_children(parent.id())
                .filter(|child| dom.kind(*child) == NodeKind::Element);
            match which.as_str() {
                "first" => elements.next().into_iter().collect(),
                "last" => elements.last().into_iter().collect(),
                _ => elements.collect(),
            }
        });
        let append = cx.arg(2);
        append_each::<E>(cx, nodes, &append)
    }
}

pub(crate) struct ElementListVersion;
impl<E: ScriptEngine> NativeFn<E> for ElementListVersion {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        let attribute = cx.arg(1);
        let attribute = cx.key_from_value(&attribute)?;
        let version = root.with_dom(|dom| {
            let extra = match attribute.as_str() {
                "class" => dom.class_epoch(),
                "any" => {
                    let (base, pending) = dom.pending_mutations();
                    base + pending.len() as u64
                },
                _ => 0,
            };
            format!("{}:{}:{extra}", dom.arena_id(), dom.structure_epoch())
        });
        cx.make_string(&version)
    }
}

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

pub(crate) struct DocumentBody;
impl<E: ScriptEngine> NativeFn<E> for DocumentBody {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let scope = cx.arg(0);
        let Some(root) = cx.owned_node(&scope)? else {
            return Ok(cx.undefined());
        };
        match root.with_dom(|dom| super::body_load::document_body(dom, root.id())) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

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

pub(crate) struct CreateDocument;
impl<E: ScriptEngine> NativeFn<E> for CreateDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let syntax = cx.arg(0);
        let syntax = match cx.value_to_string(&syntax)?.as_str() {
            "html" => MarkupSyntax::Html,
            _ => MarkupSyntax::Xml,
        };
        let content_type = cx.arg(1);
        let content_type = cx.value_to_string(&content_type)?;
        let format = DocumentFormat {
            syntax,
            content_type,
        };
        match with_dom::<E, _>(cx, |dom| {
            let document = dom.create_document();
            dom.set_document_format(document, format);
            document
        }) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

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

pub(crate) struct CreateFragment;
impl<E: ScriptEngine> NativeFn<E> for CreateFragment {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        match with_dom::<E, _>(cx, |dom| dom.create_fragment()) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}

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

pub(crate) struct NodeType;
impl<E: ScriptEngine> NativeFn<E> for NodeType {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("0");
        };
        let n = id.with_dom(|dom| super::plain_moves::node_type_number(dom.kind(id.id())));
        cx.make_string(&n.to_string())
    }
}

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

pub(crate) struct GetOuterHtml;
impl<E: ScriptEngine> NativeFn<E> for GetOuterHtml {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let node = cx.arg(0);
        let Some(id) = cx.owned_node(&node)? else {
            return cx.make_string("");
        };
        let options = super::registries::markup_options::<E>(cx, 1)?;
        let html = id.with_dom(|dom| dom.outer_html_units(id.id(), &options));
        cx.make_dom_string(&html)
    }
}

pub(crate) struct ParseDocument;
impl<E: ScriptEngine> NativeFn<E> for ParseDocument {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let source_v = cx.arg(0);
        let kind_v = cx.arg(1);
        let source = cx.value_to_string(&source_v)?;
        let content_type = cx.value_to_string(&kind_v)?;
        let format = DocumentFormat::from_content_type(Some(&content_type));
        let parsed = if format.is_html() {
            genet_static_dom::StaticDocument::parse(&source)
        } else {
            let Ok(parsed) = genet_static_dom::StaticDocument::parse_xml_checked(&source) else {
                return Ok(cx.undefined());
            };
            parsed
        };
        if parsed.document_element().is_none() {
            return Ok(cx.undefined());
        }
        match with_host_state::<E, _>(cx, |host| {
            let doc = host.dom.create_document();
            clone_into(&parsed, parsed.document(), &mut host.dom, doc);
            host.dom.set_document_format(doc, format);
            markup_insertion::start_inert_scripts(host, doc);
            doc
        }) {
            Some(node) => reflect_pinned::<E>(cx, node.raw() as u64),
            None => Ok(cx.undefined()),
        }
    }
}
