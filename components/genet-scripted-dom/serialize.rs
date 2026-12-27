use std::io;

use html5ever::serialize::{HtmlSerializer, SerializeOpts};
use layout_dom_api::{LayoutDom, NodeKind, SlotAssignmentMode};
use markup5ever::serialize::{Serializer, TraversalScope};

use crate::{CharacterData, ElementRegistry, NodeId, ScriptedDom};

#[derive(Clone, Debug, Default)]
pub struct MarkupOptions {
    pub serializable_shadow_roots: bool,
    pub shadow_roots: Vec<NodeId>,
    pub document_registry: ElementRegistry,
    pub is_inert: bool,
}

fn attribute_name(local: &str) -> markup5ever::QualName {
    let local = markup5ever::LocalName::from(local);
    markup5ever::QualName::new(None, markup5ever::ns!(), local)
}

struct HtmlOutput {
    html: HtmlSerializer<Vec<u8>>,
}

impl HtmlOutput {
    fn character_data(
        &mut self,
        value: Option<&CharacterData>,
        write: impl FnOnce(&mut HtmlSerializer<Vec<u8>>, &str) -> io::Result<()>,
    ) -> io::Result<()> {
        let key = value.map(CharacterData::key);
        write(&mut self.html, key.as_deref().unwrap_or(""))
    }

    fn key(self) -> String {
        String::from_utf8(self.html.writer).expect("html5ever emits UTF-8")
    }

    fn scalar_text(self) -> String {
        let key = self.key();
        if !key.contains('\u{e000}') {
            return key;
        }
        crate::fragment_strings::key_projection(&key).into_owned()
    }

    fn units(self) -> Vec<u16> {
        crate::fragment_strings::key_units(&self.key())
    }
}

struct SerializableNode<'a> {
    dom: &'a ScriptedDom,
    id: NodeId,
    options: &'a MarkupOptions,
    document: ElementRegistry,
    is_inert: bool,
}

impl SerializableNode<'_> {
    fn child(&self, id: NodeId) -> SerializableNode<'_> {
        SerializableNode { id, ..*self }
    }

    fn serialize_children(&self, serializer: &mut HtmlOutput) -> io::Result<()> {
        if let Some(contents) = self.dom.template_contents_of(self.id) {
            return SerializableNode {
                id: contents,
                document: ElementRegistry::Null,
                is_inert: true,
                ..*self
            }
            .serialize_children(serializer);
        }
        for &child in &self.dom.node(self.id).children {
            self.child(child)
                .serialize(serializer, TraversalScope::IncludeNode)?;
        }
        Ok(())
    }

    fn names_its_registry(&self) -> bool {
        let node = self.dom.node(self.id);
        let own = node.registry.seen(self.is_inert);
        let parent = node.parent.filter(|&parent| {
            matches!(
                self.dom.kind(parent),
                NodeKind::Element | NodeKind::ShadowRoot
            )
        });
        let inherited = parent.map_or(self.document, |parent| {
            self.dom.registry(parent).seen(self.is_inert)
        });
        own != inherited
            && own != ElementRegistry::Global
            && node
                .name
                .as_ref()
                .is_some_and(|name| name.ns == markup5ever::ns!(html))
            && !node.keeps_null_registry()
    }

    fn shadow_names_its_registry(&self, root: NodeId) -> bool {
        let own = self.dom.registry(root).seen(self.is_inert);
        own != self.document || matches!(own, ElementRegistry::Scoped(_))
    }

    fn serialize_shadow_root(&self, serializer: &mut HtmlOutput) -> io::Result<()> {
        let Some(root) = self.dom.shadow_root_of(self.id) else {
            return Ok(());
        };
        let Some(init) = self.dom.shadow_init(root) else {
            return Ok(());
        };
        if !(self.options.serializable_shadow_roots && init.serializable)
            && !self.options.shadow_roots.contains(&root)
        {
            return Ok(());
        }
        let name = markup5ever::QualName::new(
            None,
            markup5ever::namespace_url!("http://www.w3.org/1999/xhtml"),
            markup5ever::LocalName::from("template"),
        );
        let is_manual = init.slot_assignment == SlotAssignmentMode::Manual;
        let attrs = [
            ("shadowrootmode", init.mode.as_str(), true),
            ("shadowrootdelegatesfocus", "", init.delegates_focus),
            ("shadowrootserializable", "", init.serializable),
            ("shadowrootslotassignment", "manual", is_manual),
            ("shadowrootclonable", "", init.clonable),
            (
                "shadowrootcustomelementregistry",
                "",
                self.shadow_names_its_registry(root),
            ),
        ]
        .into_iter()
        .filter(|(_, _, is_written)| *is_written)
        .map(|(local, value, _)| (attribute_name(local), value))
        .collect::<Vec<_>>();
        serializer.html.start_elem(
            name.clone(),
            attrs.iter().map(|(name, value)| (name, *value)),
        )?;
        self.child(root).serialize_children(serializer)?;
        serializer.html.end_elem(name)
    }
}

impl SerializableNode<'_> {
    fn serialize(
        &self,
        serializer: &mut HtmlOutput,
        traversal_scope: TraversalScope,
    ) -> io::Result<()> {
        let node = self.dom.node(self.id);
        match traversal_scope {
            TraversalScope::IncludeNode => match node.kind {
                NodeKind::Element => match &node.name {
                    Some(name) => {
                        let is_value = node
                            .is_value
                            .as_deref()
                            .filter(|_| node.is_attribute().is_none());
                        let implied = [
                            is_value.map(|value| (attribute_name("is"), value)),
                            self.names_its_registry()
                                .then(|| (attribute_name("customelementregistry"), "")),
                        ];
                        let implied = implied.iter().flatten().map(|(name, value)| (name, *value));
                        serializer.html.start_elem(
                            name.clone(),
                            implied.chain(
                                node.attrs
                                    .iter()
                                    .map(|entry| (&entry.name, entry.value.as_str())),
                            ),
                        )?;
                        self.serialize_shadow_root(serializer)?;
                        self.serialize_children(serializer)?;
                        serializer.html.end_elem(name.clone())?;
                    },
                    None => self.serialize_children(serializer)?,
                },
                NodeKind::Text => {
                    serializer.character_data(node.text.as_ref(), |html, value| {
                        html.write_text(value)
                    })?;
                },
                NodeKind::Comment => {
                    serializer.character_data(node.text.as_ref(), |html, value| {
                        html.write_comment(value)
                    })?;
                },
                NodeKind::Doctype => {
                    serializer.html.write_doctype(
                        node.text
                            .as_ref()
                            .map(crate::CharacterData::key)
                            .as_deref().unwrap_or("html"),
                    )?;
                },
                NodeKind::Attribute => {},
                NodeKind::CdataSection => {
                    serializer.character_data(node.text.as_ref(), |html, value| {
                        html.write_text(value)
                    })?;
                },
                NodeKind::Document | NodeKind::DocumentFragment | NodeKind::ShadowRoot => {
                    self.serialize_children(serializer)?;
                },
                NodeKind::ProcessingInstruction => {
                    let target = node.name.as_ref().map_or("", |n| n.local.as_str());
                    serializer.character_data(node.text.as_ref(), |html, value| {
                        html.write_processing_instruction(target, value)
                    })?;
                },
            },
            TraversalScope::ChildrenOnly(_) => {
                self.serialize_shadow_root(serializer)?;
                self.serialize_children(serializer)?;
            },
        }
        Ok(())
    }
}

impl ScriptedDom {
    pub fn outer_html(&self, node: NodeId) -> String {
        let options = MarkupOptions::default();
        self.serialize_scope_with(node, TraversalScope::IncludeNode, &options)
            .scalar_text()
    }

    pub fn inner_html(&self, node: NodeId) -> String {
        let options = MarkupOptions::default();
        self.serialize_scope_with(node, TraversalScope::ChildrenOnly(None), &options)
            .scalar_text()
    }

    pub fn inner_html_with_shadow_roots(&self, node: NodeId) -> String {
        let options = MarkupOptions {
            serializable_shadow_roots: true,
            ..MarkupOptions::default()
        };
        self.serialize_scope_with(node, TraversalScope::ChildrenOnly(None), &options)
            .scalar_text()
    }

    pub fn outer_html_with_shadow_roots(&self, node: NodeId) -> String {
        let options = MarkupOptions {
            serializable_shadow_roots: true,
            ..MarkupOptions::default()
        };
        self.serialize_scope_with(node, TraversalScope::IncludeNode, &options)
            .scalar_text()
    }

    pub fn inner_html_units(&self, node: NodeId, options: &MarkupOptions) -> Vec<u16> {
        self.serialize_scope_with(node, TraversalScope::ChildrenOnly(None), options)
            .units()
    }

    pub fn outer_html_units(&self, node: NodeId, options: &MarkupOptions) -> Vec<u16> {
        self.serialize_scope_with(node, TraversalScope::IncludeNode, options)
            .units()
    }

    fn serialize_scope_with(
        &self,
        node: NodeId,
        traversal_scope: TraversalScope,
        options: &MarkupOptions,
    ) -> HtmlOutput {
        let opts = SerializeOpts {
            traversal_scope: traversal_scope.clone(),
            ..SerializeOpts::default()
        };
        let mut output = HtmlOutput {
            html: HtmlSerializer::new(Vec::new(), opts),
        };
        SerializableNode {
            dom: self,
            id: node,
            options,
            document: options.document_registry.seen(options.is_inert),
            is_inert: options.is_inert,
        }
        .serialize(&mut output, traversal_scope)
        .expect("serializing the scripted DOM to a Vec is infallible");
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use html5ever::{local_name, ns};
    use layout_dom_api::{LayoutDomMut, QualName};

    fn html(local: markup5ever::LocalName) -> QualName {
        QualName::new(None, ns!(html), local)
    }

    #[test]
    fn outer_html_emits_tag_attrs_and_escaped_text() {
        let mut dom = ScriptedDom::new();
        let div = dom.create_element(html(local_name!("div")));
        dom.set_attribute(div, QualName::new(None, ns!(), local_name!("class")), "x");
        let text = dom.create_text("hi & bye");
        dom.append_child(div, text);
        assert_eq!(dom.outer_html(div), r#"<div class="x">hi &amp; bye</div>"#);
    }

    #[test]
    fn inner_html_skips_the_node_itself() {
        let mut dom = ScriptedDom::new();
        let div = dom.create_element(html(local_name!("div")));
        let span = dom.create_element(html(local_name!("span")));
        dom.append_child(div, span);
        assert_eq!(dom.inner_html(div), "<span></span>");
    }

    #[test]
    fn void_elements_get_no_close_tag() {
        let mut dom = ScriptedDom::new();
        let br = dom.create_element(html(local_name!("br")));
        assert_eq!(dom.outer_html(br), "<br>");
    }
}
