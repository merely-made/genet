use genet_static_dom::xml::{XmlError, XmlEvent, XmlLimits, XmlReader};
use html5ever::local_name;

use super::*;
use crate::document_format::DocumentFormat;

const PAGE_LIMITS: XmlLimits = XmlLimits {
    element_depth: 512,
    ..XmlLimits::DEFAULT
};

const ERROR_STYLE: &str = "display: block; margin: 1em; padding: 0.5em 1em; \
    border: 2px solid #c33; background: #fee; color: black; font: 1em sans-serif";

struct OpenElement {
    node: NodeId,
    children: NodeId,
}

pub struct XmlDocumentParser<A: DomAccess> {
    access: A,
    policy: Rc<ParserPolicy>,
    source: RefCell<String>,
    reader: RefCell<Option<XmlReader>>,
    open: RefCell<Vec<OpenElement>>,
}

impl<A: DomAccess> XmlDocumentParser<A> {
    pub(super) fn new(access: A, policy: Rc<ParserPolicy>) -> Self {
        Self {
            access,
            policy,
            source: RefCell::default(),
            reader: RefCell::default(),
            open: RefCell::default(),
        }
    }

    pub(super) fn policy(&self) -> &Rc<ParserPolicy> {
        &self.policy
    }

    pub(super) fn push_source(&self, source: &str) {
        assert!(
            self.reader.borrow().is_none(),
            "an XML document is read from its whole source at once"
        );
        self.source.borrow_mut().push_str(source);
    }

    pub(super) fn resume(&self) -> ParsePause {
        let mut reader = self.reader.borrow_mut();
        let reader = reader.get_or_insert_with(|| XmlReader::new(&self.source.take(), PAGE_LIMITS));
        loop {
            match reader.next_event() {
                Ok(Some(event)) => {
                    if let Some(pause) = self.apply(event) {
                        return pause;
                    }
                },
                Ok(None) => {
                    if let Some(notice) = reader.take_notice() {
                        self.access
                            .with(|dom| show_error(dom, MISSING_ENTITY, &notice));
                    }
                    return ParsePause::Done;
                },
                Err(error) => {
                    let open = self.open.take();
                    self.access.with(|dom| {
                        for element in open.iter().rev() {
                            dom.close_style_owner(self.policy.element_of(element.node));
                        }
                        show_error(dom, CUT_SHORT, &error);
                    });
                    return ParsePause::Done;
                },
            }
        }
    }

    fn apply(&self, event: XmlEvent) -> Option<ParsePause> {
        let parent = self.open.borrow().last().map(|element| element.children);
        let parent = parent.map(|id| self.policy.element_of(id));
        match event {
            XmlEvent::StartElement { name, attributes } => {
                return self.start_element(parent, name, attributes);
            },
            XmlEvent::EndElement => return self.end_element(),
            _ => {},
        }
        self.access.with(|dom| {
            let node = match event {
                XmlEvent::Doctype {
                    name,
                    public_id,
                    system_id,
                } => dom.create_doctype(&name, &public_id, &system_id),
                XmlEvent::Text(text) => dom.create_text(&text),
                XmlEvent::CdataSection(text) => dom.create_cdata_section(&text),
                XmlEvent::Comment(text) => dom.create_comment(&text),
                XmlEvent::ProcessingInstruction { target, data } => {
                    dom.create_processing_instruction(&target, &data)
                },
                XmlEvent::StartElement { .. } | XmlEvent::EndElement => return,
            };
            let parent = parent.unwrap_or_else(|| dom.document());
            dom.append_child(parent, node);
        });
        None
    }

    fn start_element(
        &self,
        parent: Option<NodeId>,
        name: QualName,
        attributes: Vec<Attribute>,
    ) -> Option<ParsePause> {
        let template = name.ns == ns!(html) && name.local == local_name!("template");
        let node = create_parsed_element(&self.access, &self.policy, name, attributes);
        let parent = parent.unwrap_or_else(|| self.access.with(|dom| dom.document()));
        insert_parsed_node(&self.access, &self.policy, parent, node, None);
        let children = match template {
            true => self.access.with(|dom| dom.ensure_template_contents(node)),
            false => node,
        };
        self.open.borrow_mut().push(OpenElement { node, children });
        self.policy.has_creations().then_some(ParsePause::Created)
    }

    fn end_element(&self) -> Option<ParsePause> {
        let element = self.open.borrow_mut().pop()?;
        let is_script = self.access.with(|dom| {
            let node = self.policy.element_of(element.node);
            dom.close_style_owner(node);
            dom.element_name(node).is_some_and(|name| {
                name.local == local_name!("script") && (name.ns == ns!(html) || name.ns == ns!(svg))
            })
        });
        is_script.then_some(ParsePause::Script(element.node))
    }

    pub(super) fn parser_guard(&self) -> (Vec<NodeId>, Option<NodeId>, Option<NodeId>) {
        let open = self.open.borrow();
        let anchor = open.last().map(|element| element.children);
        guarded(&self.policy, open.iter().map(|element| element.node), anchor, None)
    }
}

struct Owned(Rc<RefCell<ScriptedDom>>);

impl DomAccess for Owned {
    fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

pub(crate) fn parse_xml_document(source: &str, format: DocumentFormat) -> ScriptedDom {
    let mut dom = ScriptedDom::new();
    let document = dom.document();
    dom.set_document_format(document, format);
    let dom = Rc::new(RefCell::new(dom));
    let parser = XmlDocumentParser::new(Owned(dom.clone()), Rc::default());
    parser.push_source(source);
    while parser.resume() != ParsePause::Done {}
    let mut dom = dom.take();
    dom.mutations.clear();
    dom
}

const CUT_SHORT: &str = "This page has an XML error, so only the part before it is shown.";
const MISSING_ENTITY: &str = "This page has an XML error, so some of its text is missing.";

fn show_error(dom: &mut ScriptedDom, summary: &str, error: &XmlError) {
    let html = |local: &str| QualName::new(None, ns!(html), LocalName::from(local));
    let document = dom.document();
    let root = dom
        .dom_children(document)
        .find(|&child| dom.kind(child) == NodeKind::Element);
    let is_html = |dom: &ScriptedDom, id| {
        dom.element_name(id)
            .is_some_and(|name| name.ns == ns!(html))
    };
    let host = match root {
        Some(root) if is_html(dom, root) => root,
        _ => {
            let page = dom.create_element(html("html"));
            let body = dom.create_element(html("body"));
            if let Some(root) = root {
                dom.remove_child(root);
                dom.append_child(body, root);
            }
            dom.append_child(page, body);
            dom.append_child(document, page);
            body
        },
    };
    let report = dom.create_element(html("parsererror"));
    dom.set_attribute(
        report,
        QualName::new(None, ns!(), LocalName::from("style")),
        ERROR_STYLE,
    );
    let text = dom.create_text(&format!("{summary} {error}"));
    dom.append_child(report, text);
    let first = dom.dom_children(host).next();
    dom.insert_before(host, report, first);
}

#[cfg(test)]
mod tests;
