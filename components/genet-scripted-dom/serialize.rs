use std::io;

use html5ever::serialize::{HtmlSerializer, SerializeOpts};
use layout_dom_api::NodeKind;
use markup5ever::serialize::{Serializer, TraversalScope};

use crate::{CharacterData, NodeId, ScriptedDom};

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
    include_shadow: bool,
}

impl SerializableNode<'_> {
    fn child(&self, id: NodeId) -> SerializableNode<'_> {
        SerializableNode {
            dom: self.dom,
            id,
            include_shadow: self.include_shadow,
        }
    }

    fn serialize_children(&self, serializer: &mut HtmlOutput) -> io::Result<()> {
        for &child in &self.dom.node(self.id).children {
            self.child(child)
                .serialize(serializer, TraversalScope::IncludeNode)?;
        }
        Ok(())
    }

    fn serialize_shadow_root(&self, serializer: &mut HtmlOutput) -> io::Result<()> {
        if !self.include_shadow {
            return Ok(());
        }
        let Some(root) = self.dom.shadow_root_of(self.id) else {
            return Ok(());
        };
        let Some(init) = self.dom.shadow_init(root) else {
            return Ok(());
        };
        if !init.serializable {
            return Ok(());
        }
        let name = markup5ever::QualName::new(
            None,
            markup5ever::namespace_url!("http://www.w3.org/1999/xhtml"),
            markup5ever::LocalName::from("template"),
        );
        let attr = |local: &str| {
            markup5ever::QualName::new(
                None,
                markup5ever::Namespace::from(""),
                markup5ever::LocalName::from(local),
            )
        };
        let mut attrs: Vec<(markup5ever::QualName, String)> =
            vec![(attr("shadowrootmode"), init.mode.as_str().to_owned())];
        if init.delegates_focus {
            attrs.push((attr("shadowrootdelegatesfocus"), String::new()));
        }
        if init.clonable {
            attrs.push((attr("shadowrootclonable"), String::new()));
        }
        attrs.push((attr("shadowrootserializable"), String::new()));
        serializer.html.start_elem(
            name.clone(),
            attrs.iter().map(|(name, value)| (name, value.as_str())),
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
                        let is_name = is_value.map(|_| {
                            let local = markup5ever::LocalName::from("is");
                            markup5ever::QualName::new(None, markup5ever::ns!(), local)
                        });
                        serializer.html.start_elem(
                            name.clone(),
                            is_name.as_ref().zip(is_value).into_iter().chain(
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
        self.serialize_scope_with(node, TraversalScope::IncludeNode, false)
            .scalar_text()
    }

    pub fn inner_html(&self, node: NodeId) -> String {
        self.serialize_scope_with(node, TraversalScope::ChildrenOnly(None), false)
            .scalar_text()
    }

    pub fn inner_html_with_shadow_roots(&self, node: NodeId) -> String {
        self.serialize_scope_with(node, TraversalScope::ChildrenOnly(None), true)
            .scalar_text()
    }

    pub fn outer_html_with_shadow_roots(&self, node: NodeId) -> String {
        self.serialize_scope_with(node, TraversalScope::IncludeNode, true)
            .scalar_text()
    }

    pub fn inner_html_units(&self, node: NodeId, include_shadow: bool) -> Vec<u16> {
        self.serialize_scope_with(node, TraversalScope::ChildrenOnly(None), include_shadow)
            .units()
    }

    pub fn outer_html_units(&self, node: NodeId) -> Vec<u16> {
        self.serialize_scope_with(node, TraversalScope::IncludeNode, false)
            .units()
    }

    fn serialize_scope_with(
        &self,
        node: NodeId,
        traversal_scope: TraversalScope,
        include_shadow: bool,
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
            include_shadow,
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
