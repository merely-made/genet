use std::fmt;

use html5ever::interface::tree_builder::{ElementFlags, NodeOrText, TreeSink};
use html5ever::{Attribute, LocalName, QualName, local_name, ns};

use super::{StaticDocument, StaticNodeId, StaticNodeKind, StaticTreeSink};

mod doctype;
mod namespaces;
mod reader;
mod syntax;
#[cfg(test)]
mod tests;

pub use reader::XmlReader;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct XmlLimits {
    pub element_depth: usize,
    pub entity_depth: usize,
    pub expanded_bytes: usize,
}

impl XmlLimits {
    pub const DEFAULT: Self = Self {
        element_depth: 5_000,
        entity_depth: 40,
        expanded_bytes: 10_000_000,
    };
}

impl Default for XmlLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum XmlEvent {
    Doctype {
        name: String,
        public_id: String,
        system_id: String,
    },
    StartElement {
        name: QualName,
        attributes: Vec<Attribute>,
    },
    EndElement,
    Text(String),
    CdataSection(String),
    Comment(String),
    ProcessingInstruction {
        target: String,
        data: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XmlError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            message,
            line,
            column,
        } = self;
        write!(f, "line {line}, column {column}: {message}")
    }
}

impl std::error::Error for XmlError {}

pub fn pseudo_attributes(data: &str) -> Option<Vec<(String, String)>> {
    let mut reader = XmlReader::fragment(&format!("<a {data}/>"), [], XmlLimits::default());
    let Ok(Some(XmlEvent::StartElement { attributes, .. })) = reader.next_event() else {
        return None;
    };
    let complete =
        reader.next_event() == Ok(Some(XmlEvent::EndElement)) && reader.next_event() == Ok(None);
    complete.then(|| {
        attributes
            .into_iter()
            .map(|attribute| {
                (
                    attribute.name.local.to_string(),
                    attribute.value.to_string(),
                )
            })
            .collect()
    })
}

pub(super) fn build(mut reader: XmlReader) -> (StaticDocument, Option<XmlError>) {
    let sink = StaticTreeSink::new();
    let mut open = vec![sink.get_document()];
    let error = loop {
        let event = match reader.next_event() {
            Ok(Some(event)) => event,
            Ok(None) => break None,
            Err(error) => break Some(error),
        };
        let parent = open[open.len() - 1];
        let node = match event {
            XmlEvent::Doctype {
                name,
                public_id,
                system_id,
            } => {
                sink.append_doctype_to_document(name.into(), public_id.into(), system_id.into());
                continue;
            },
            XmlEvent::StartElement { name, attributes } => {
                let template = name.ns == ns!(html) && name.local == local_name!("template");
                let mut flags = ElementFlags::default();
                flags.template = template;
                let node = sink.create_element(name, attributes, flags);
                open.push(if template {
                    sink.get_template_contents(&node)
                } else {
                    node
                });
                node
            },
            XmlEvent::EndElement => {
                open.pop();
                continue;
            },
            XmlEvent::Text(text) => push(&sink, StaticNodeKind::Text(text)),
            XmlEvent::CdataSection(text) => push(&sink, StaticNodeKind::CdataSection(text)),
            XmlEvent::Comment(text) => push(&sink, StaticNodeKind::Comment(text)),
            XmlEvent::ProcessingInstruction { target, data } => push(
                &sink,
                StaticNodeKind::ProcessingInstruction {
                    name: QualName::new(None, ns!(), LocalName::from(target)),
                    contents: data,
                },
            ),
        };
        sink.append(&parent, NodeOrText::AppendNode(node));
    };
    let mut document = sink.finish();
    document.html = false;
    (document, error)
}

fn push(sink: &StaticTreeSink, kind: StaticNodeKind) -> StaticNodeId {
    sink.tree.borrow_mut().push(kind)
}
