use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use html5ever::interface::ElemName;
use html5ever::interface::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::StrTendril;
use html5ever::{Attribute, ParseOpts, QualName, driver, ns};
use layout_dom_api::{
    LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, ShadowRootInit, ShadowRootMode,
    SlotAssignmentMode, may_host_shadow_tree,
};

use crate::document_format::MarkupSyntax;
use crate::{ElementRegistry, NodeId, ScriptedDom};

pub trait DomAccess {
    fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R;
}

#[derive(Default)]
pub struct ParserPolicy {
    inner: RefCell<PolicyState>,
}

#[derive(Default)]
struct PolicyState {
    creations: Creations,
    foreign_scripts: Vec<NodeId>,
    parser_created_scripts: HashSet<NodeId>,
}

impl ParserPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_foreign_scripts(&self) -> Vec<NodeId> {
        std::mem::take(&mut self.inner.borrow_mut().foreign_scripts)
    }

    pub fn is_parser_created_script(&self, id: NodeId) -> bool {
        self.inner.borrow().parser_created_scripts.contains(&id)
    }

    pub fn clear_parser_created_script(&self, id: NodeId) {
        self.inner.borrow_mut().parser_created_scripts.remove(&id);
    }

    fn note_foreign_script(&self, id: NodeId) {
        self.inner.borrow_mut().foreign_scripts.push(id);
    }

    fn note_parser_created_script(&self, id: NodeId) {
        self.inner.borrow_mut().parser_created_scripts.insert(id);
    }
}

#[derive(Clone)]
pub struct ScriptedElemName(QualName);

impl fmt::Debug for ScriptedElemName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl ElemName for ScriptedElemName {
    fn ns(&self) -> &Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

pub struct ScriptedTreeSink<A: DomAccess> {
    access: A,
    policy: Rc<ParserPolicy>,
    content_target: RefCell<HashMap<NodeId, NodeId>>,
    already_started: RefCell<HashSet<NodeId>>,
    mathml_integration_points: RefCell<HashSet<NodeId>>,
    created_unpopped: RefCell<HashSet<NodeId>>,
    anchor: RefCell<Option<NodeId>>,
    form_element: RefCell<Option<NodeId>>,
    text_source: Option<document_parser::TextSourceCapture>,
}

impl<A: DomAccess> ScriptedTreeSink<A> {
    fn new(access: A, policy: Rc<ParserPolicy>) -> Self {
        Self {
            access,
            policy,
            content_target: RefCell::new(HashMap::new()),
            already_started: RefCell::new(HashSet::new()),
            mathml_integration_points: RefCell::new(HashSet::new()),
            created_unpopped: RefCell::new(HashSet::new()),
            anchor: RefCell::new(None),
            form_element: RefCell::new(None),
            text_source: None,
        }
    }

    fn note_insertion(&self, parent: NodeId, child: Option<NodeId>) {
        let mut anchor = self.anchor.borrow_mut();
        if child.is_some() && *anchor == child {
            return;
        }
        *anchor = Some(parent);
    }

    fn element_of(&self, handle: &NodeId) -> NodeId {
        self.policy.element_of(*handle)
    }

    fn element_in(&self, child: NodeOrText<NodeId>) -> NodeOrText<NodeId> {
        match child {
            NodeOrText::AppendNode(node) => NodeOrText::AppendNode(self.element_of(&node)),
            text => text,
        }
    }

    fn append_node_or_text(&self, parent: NodeId, child: NodeOrText<NodeId>) {
        match child {
            NodeOrText::AppendNode(node) => {
                insert_parsed_node(&self.access, &self.policy, parent, node, None);
            },
            NodeOrText::AppendText(text) => {
                let node = self.access.with(|dom| {
                if let Some(last) = dom.dom_children(parent).last() {
                    if dom.kind(last) == NodeKind::Text {
                        dom.append_parser_text(last, &text);
                        return last;
                    }
                }
                let node = dom.create_text(&text);
                dom.append_child(parent, node);
                node
                });
                if let Some(capture) = &self.text_source { capture.note(node, &text); }
            },
        }
    }
}

impl<A: DomAccess> TreeSink for ScriptedTreeSink<A> {
    type Handle = NodeId;
    type Output = ();
    type ElemName<'a>
        = ScriptedElemName
    where
        A: 'a;

    fn finish(self) {}

    fn parse_error(&self, _msg: std::borrow::Cow<'static, str>) {}

    fn get_document(&self) -> NodeId {
        self.access.with(|dom| dom.document())
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> ScriptedElemName {
        let target = self.element_of(target);
        self.access.with(|dom| {
            ScriptedElemName(
                dom.element_name(target)
                    .expect("node is not an element")
                    .clone(),
            )
        })
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> NodeId {
        let is_foreign_script = name.ns != ns!(html) && &*name.local == "script";
        let is_form = &*name.local == "form";
        let id = create_parsed_element(&self.access, &self.policy, name, attrs);
        if flags.template {
            let contents = self.access.with(|dom| dom.ensure_template_contents(id));
            self.content_target.borrow_mut().insert(id, contents);
        }
        if flags.mathml_annotation_xml_integration_point {
            self.mathml_integration_points.borrow_mut().insert(id);
        }
        if is_foreign_script {
            self.policy.note_foreign_script(id);
        }
        if is_form {
            *self.form_element.borrow_mut() = Some(id);
        }
        self.created_unpopped.borrow_mut().insert(id);
        *self.anchor.borrow_mut() = Some(id);
        id
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        self.access.with(|dom| dom.create_comment(&text))
    }

    fn create_pi(&self, target: StrTendril, data: StrTendril) -> NodeId {
        self.access
            .with(|dom| dom.create_processing_instruction(&target, &data))
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        let (parent, child) = (self.element_of(parent), self.element_in(child));
        self.note_insertion(
            parent,
            match &child {
                NodeOrText::AppendNode(node) => Some(*node),
                NodeOrText::AppendText(_) => None,
            },
        );
        self.append_node_or_text(parent, child);
    }

    fn pop(&self, node: &NodeId) {
        self.created_unpopped.borrow_mut().remove(node);
        if *self.form_element.borrow() == Some(*node) {
            *self.form_element.borrow_mut() = None;
        }
        let mut anchor = self.anchor.borrow_mut();
        let element = self.element_of(node);
        self.access.with(|dom| dom.close_style_owner(element));
        if anchor.is_some_and(|anchor| self.element_of(&anchor) == element) {
            *anchor = self.access.with(|dom| dom.parent(element));
        }
    }

    fn append_before_sibling(&self, sibling: &NodeId, child: NodeOrText<NodeId>) {
        let (sibling, child) = (self.element_of(sibling), self.element_in(child));
        if let Some(parent) = self.access.with(|dom| dom.parent(sibling)) {
            self.note_insertion(
                parent,
                match &child {
                    NodeOrText::AppendNode(node) => Some(*node),
                    NodeOrText::AppendText(_) => None,
                },
            );
        }
        match child {
            NodeOrText::AppendNode(node) => {
                if let Some(parent) = self.access.with(|dom| dom.parent(sibling)) {
                    insert_parsed_node(&self.access, &self.policy, parent, node, Some(sibling));
                }
            },
            NodeOrText::AppendText(text) => {
                let node = self.access.with(|dom| {
                let parent = dom.parent(sibling)?;
                let kids: Vec<NodeId> = dom.dom_children(parent).collect();
                if let Some(pos) = kids.iter().position(|&c| c == sibling) {
                    if pos > 0 && dom.kind(kids[pos - 1]) == NodeKind::Text {
                        let previous = kids[pos - 1];
                        dom.append_parser_text(previous, &text);
                        return Some(previous);
                    }
                }
                let node = dom.create_text(&text);
                dom.insert_before(parent, node, Some(sibling));
                Some(node)
                });
                if let Some(capture) = &self.text_source && let Some(node) = node { capture.note(node, &text); }
            },
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        let table = self.element_of(element);
        let has_parent = self.access.with(|dom| dom.parent(table).is_some());
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            let child = self.element_in(child);
            self.append_node_or_text(self.element_of(prev_element), child);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        self.access.with(|dom| {
            let doctype = dom.create_doctype(&name, &public_id, &system_id);
            let document = dom.document();
            dom.append_child(document, doctype);
        });
    }

    fn mark_script_already_started(&self, node: &NodeId) {
        self.already_started.borrow_mut().insert(*node);
    }

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        if let Some(&target) = self.content_target.borrow().get(target) {
            return target;
        }
        self.access
            .with(|dom| dom.ensure_template_contents(*target))
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        self.element_of(x) == self.element_of(y)
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.access.with(|dom| {
            let document = dom.document();
            dom.set_quirks_mode(document, mode);
        });
    }

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<Attribute>) {
        self.access.with(|dom| {
            for attr in attrs {
                if dom
                    .attribute(*target, &attr.name.ns, &attr.name.local)
                    .is_none()
                {
                    dom.set_attribute(*target, attr.name, &attr.value);
                }
            }
        });
    }

    fn remove_from_parent(&self, target: &NodeId) {
        let target = self.element_of(target);
        self.access.with(|dom| dom.remove_child(target));
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        let (node, new_parent) = (self.element_of(node), self.element_of(new_parent));
        let children: Vec<NodeId> = self.access.with(|dom| dom.dom_children(node).collect());
        for child in children {
            self.access.with(|dom| dom.append_child(new_parent, child));
        }
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &NodeId) -> bool {
        self.mathml_integration_points.borrow().contains(handle)
    }

    fn allow_declarative_shadow_roots(&self, intended_parent: &NodeId) -> bool {
        let intended_parent = self.element_of(intended_parent);
        let host = self.access.with(|dom| {
            let name = dom.element_name(intended_parent)?;
            Some((dom.registry(intended_parent), name.local.to_string()))
        });
        host.is_none_or(|(registry, local)| !self.policy.refuses_shadow(registry, &local))
    }

    fn attach_declarative_shadow(
        &self,
        location: &NodeId,
        template: &NodeId,
        attrs: &[Attribute],
    ) -> bool {
        let host = self.element_of(location);
        let template = *template;
        let attr = |name: &str| {
            attrs
                .iter()
                .find(|a| *a.name.local == *name)
                .map(|a| a.value.to_string())
        };
        let mode = match attr("shadowrootmode").as_deref() {
            Some("open") => ShadowRootMode::Open,
            Some("closed") => ShadowRootMode::Closed,
            _ => return false,
        };
        let init = ShadowRootInit {
            mode,
            delegates_focus: attr("shadowrootdelegatesfocus").is_some(),
            clonable: attr("shadowrootclonable").is_some(),
            serializable: attr("shadowrootserializable").is_some(),
            slot_assignment: match attr("shadowrootslotassignment").as_deref() {
                Some("manual") => SlotAssignmentMode::Manual,
                _ => SlotAssignmentMode::Named,
            },
        };
        let root = self.access.with(|dom| {
            let local = dom.element_name(host).map(|n| n.local.to_string());
            if !local.as_deref().is_some_and(may_host_shadow_tree)
                || dom.shadow_root_of(host).is_some()
            {
                return None;
            }
            let root = dom.attach_shadow_unchecked(host, init, true);
            let keeps_null = attr("shadowrootcustomelementregistry").is_some();
            dom.set_declarative_registry(root, keeps_null);
            Some(root)
        });
        match root {
            Some(root) => {
                self.content_target.borrow_mut().insert(template, root);
                true
            },
            None => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParsePause {
    Script(NodeId),
    Created,
    Done,
}

fn guarded(
    policy: &ParserPolicy,
    open: impl IntoIterator<Item = NodeId>,
    anchor: Option<NodeId>,
    form: Option<NodeId>,
) -> (Vec<NodeId>, Option<NodeId>, Option<NodeId>) {
    let mut open: Vec<NodeId> = open.into_iter().map(|id| policy.element_of(id)).collect();
    open.extend(policy.nodes_in_creation());
    (open, anchor.map(|id| policy.element_of(id)), form)
}

mod creation;
mod document_parser;
mod xml_document;
use creation::{Creations, create_parsed_element, insert_parsed_node};
pub use document_parser::HtmlDocumentParser;
pub use xml_document::XmlDocumentParser;
pub(crate) use xml_document::parse_xml_document;

pub enum DocumentParser<A: DomAccess> {
    Html(HtmlDocumentParser<A>),
    Xml(XmlDocumentParser<A>),
}

impl<A: DomAccess> DocumentParser<A> {
    pub fn new(access: A, policy: Rc<ParserPolicy>, syntax: MarkupSyntax) -> Self {
        match syntax {
            MarkupSyntax::Html => Self::Html(HtmlDocumentParser::new(access, policy)),
            MarkupSyntax::Xml => Self::Xml(XmlDocumentParser::new(access, policy)),
        }
    }

    pub fn policy(&self) -> &Rc<ParserPolicy> {
        match self {
            Self::Html(parser) => parser.policy(),
            Self::Xml(parser) => parser.policy(),
        }
    }

    pub fn push_source(&self, source: &str) {
        match self {
            Self::Html(parser) => parser.push_source(source),
            Self::Xml(parser) => parser.push_source(source),
        }
    }

    pub fn enter_script(&self) {
        if let Self::Html(parser) = self {
            parser.enter_script();
        }
    }

    pub fn leave_script(&self) {
        if let Self::Html(parser) = self {
            parser.leave_script();
        }
    }

    pub fn write(&self, source: &str) {
        if let Self::Html(parser) = self {
            parser.write(source);
        }
    }

    pub fn pump_written(&self) -> ParsePause {
        match self {
            Self::Html(parser) => parser.pump_written(),
            Self::Xml(_) => ParsePause::Done,
        }
    }

    pub fn resume(&self) -> ParsePause {
        match self {
            Self::Html(parser) => parser.resume(),
            Self::Xml(parser) => parser.resume(),
        }
    }

    pub fn parser_guard(&self) -> (Vec<NodeId>, Option<NodeId>, Option<NodeId>) {
        match self {
            Self::Html(parser) => parser.parser_guard(),
            Self::Xml(parser) => parser.parser_guard(),
        }
    }

    pub fn script_already_started(&self, node: NodeId) -> bool {
        match self {
            Self::Html(parser) => parser.script_already_started(node),
            Self::Xml(_) => false,
        }
    }

    pub fn end(self) {
        if let Self::Html(parser) = self {
            parser.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use layout_dom_api::LayoutDom;

    use super::*;

    struct CellAccess(Rc<RefCell<ScriptedDom>>);

    impl DomAccess for CellAccess {
        fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
            f(&mut self.0.borrow_mut())
        }
    }

    fn parse_pauses(html: &str) -> (Rc<RefCell<ScriptedDom>>, Vec<String>) {
        let dom = Rc::new(RefCell::new(ScriptedDom::new()));
        let policy = Rc::new(ParserPolicy::new());
        let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), policy);
        parser.push_source(html);
        let mut seen = Vec::new();
        loop {
            match parser.resume() {
                ParsePause::Done => break,
                ParsePause::Created => unreachable!("no element is defined"),
                ParsePause::Script(node) => {
                    let text = {
                        let dom = dom.borrow();
                        dom.dom_children(node)
                            .next()
                            .and_then(|c| dom.text(c).map(str::to_owned))
                            .unwrap_or_default()
                    };
                    seen.push(text);
                },
            }
        }
        parser.end();
        (dom, seen)
    }

    #[test]
    fn pauses_at_each_script_in_document_order() {
        let (_dom, seen) =
            parse_pauses("<body><script>one</script><p>x</p><script>two</script></body>");
        assert_eq!(seen, vec!["one".to_owned(), "two".to_owned()]);
    }

    #[test]
    fn the_tree_is_only_built_as_far_as_the_pause() {
        let dom = Rc::new(RefCell::new(ScriptedDom::new()));
        let policy = Rc::new(ParserPolicy::new());
        let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), policy);
        parser.push_source("<body><script>s</script><p id=later>x</p></body>");
        assert!(matches!(parser.resume(), ParsePause::Script(_)));
        let count = {
            let dom = dom.borrow();
            let mut n = 0;
            let mut stack = vec![dom.document()];
            while let Some(id) = stack.pop() {
                n += 1;
                stack.extend(dom.dom_children(id));
            }
            n
        };
        assert!(
            count < 8,
            "tree should be partial at the pause, got {count}"
        );
        assert!(matches!(parser.resume(), ParsePause::Done));
        parser.end();
    }

    #[test]
    fn document_write_reenters_the_token_stream_at_the_insertion_point() {
        let dom = Rc::new(RefCell::new(ScriptedDom::new()));
        let policy = Rc::new(ParserPolicy::new());
        let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), policy);
        parser.push_source("<body><script>w</script><span id=after></span></body>");
        assert!(matches!(parser.resume(), ParsePause::Script(_)));
        parser.enter_script();
        parser.write("<b id=written></b>");
        parser.leave_script();
        assert!(matches!(parser.resume(), ParsePause::Done));
        parser.end();
        let dom = dom.borrow();
        let mut order = Vec::new();
        let mut stack = vec![dom.document()];
        while let Some(id) = stack.pop() {
            if let Some(name) = dom.element_name(id) {
                order.push(name.local.to_string());
            }
            let kids: Vec<NodeId> = dom.dom_children(id).collect();
            stack.extend(kids.into_iter().rev());
        }
        let b = order.iter().position(|n| n == "b").expect("written <b>");
        let span = order.iter().position(|n| n == "span").expect("<span>");
        assert!(b < span, "document.write must insert before later source");
    }

    fn ids(dom: &ScriptedDom) -> String {
        let id = (Namespace::from(""), LocalName::from("id"));
        let mut found = Vec::new();
        let mut stack = vec![dom.document()];
        while let Some(node) = stack.pop() {
            found.extend(dom.attribute(node, &id.0, &id.1).map(str::to_owned));
            let children: Vec<NodeId> = dom.dom_children(node).collect();
            stack.extend(children.into_iter().rev());
        }
        found.join(" ")
    }

    #[test]
    fn each_script_writes_right_behind_itself() {
        for defined in [None, Some((ElementRegistry::Global, "x-other".to_owned(), false))] {
            let dom = Rc::new(RefCell::new(ScriptedDom::new()));
            let policy = Rc::new(ParserPolicy::new());
            policy.set_definitions(defined);
            let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), policy);
            parser.push_source("<body><script>outer</script><i id=source></i>");
            assert!(matches!(parser.resume(), ParsePause::Script(_)));

            parser.enter_script();
            parser.write("<i id=a></i><script>inner</script><i id=b></i>");
            assert!(matches!(parser.pump_written(), ParsePause::Script(_)));
            assert_eq!(ids(&dom.borrow()), "a");

            parser.enter_script();
            parser.write("<i id=c></i>");
            assert!(matches!(parser.pump_written(), ParsePause::Done));
            assert_eq!(ids(&dom.borrow()), "a c");
            parser.write("<i id=d></i><script>waits</script><i id=e></i>");
            assert!(matches!(parser.pump_written(), ParsePause::Script(_)));
            parser.write("<i id=f></i>");
            parser.leave_script();

            parser.write("<i id=g></i>");
            parser.leave_script();
            assert_eq!(ids(&dom.borrow()), "a c d");

            parser.enter_script();
            parser.write("<i id=h></i>");
            assert!(matches!(parser.pump_written(), ParsePause::Done));
            parser.leave_script();
            assert!(matches!(parser.resume(), ParsePause::Done));
            parser.end();
            assert_eq!(ids(&dom.borrow()), "a c d h e f b g source");
        }
    }

    #[test]
    fn text_written_from_outside_goes_to_the_end() {
        let dom = Rc::new(RefCell::new(ScriptedDom::new()));
        let policy = Rc::new(ParserPolicy::new());
        let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), policy);
        parser.write("<body><script>waits</script><i id=a></i>");
        assert!(matches!(parser.resume(), ParsePause::Script(_)));
        parser.write("<i id=b></i>");
        parser.write("<i id=c></i>");
        assert!(matches!(parser.resume(), ParsePause::Done));
        parser.end();
        assert_eq!(ids(&dom.borrow()), "a b c");
    }

    #[test]
    fn a_declarative_template_becomes_a_shadow_root_at_parse_time() {
        let (dom, _) = parse_pauses(
            "<body><div id=host><template shadowrootmode=open><span></span></template></div></body>",
        );
        let dom = dom.borrow();
        let host = find_local(&dom, "div").expect("host");
        let root = dom.shadow_root_of(host).expect("declarative shadow root");
        assert_eq!(dom.dom_children(root).count(), 1);
        assert!(find_local(&dom, "template").is_none());
    }

    #[test]
    fn a_disabled_definition_leaves_the_template_ordinary() {
        let dom = Rc::new(RefCell::new(ScriptedDom::new()));
        let policy = Rc::new(ParserPolicy::new());
        policy.set_definitions([(ElementRegistry::Global, "shadow-disabled".to_owned(), true)]);
        let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), Rc::clone(&policy));
        parser.push_source(
            "<body><shadow-disabled><template shadowrootmode=open><span></span></template>\
             </shadow-disabled></body>",
        );
        while !matches!(parser.resume(), ParsePause::Done) {
            while let Some(handle) = policy.next_creation() {
                policy.settle_creation(&mut dom.borrow_mut(), handle);
                policy.insert_creation(&mut dom.borrow_mut());
            }
        }
        parser.end();
        let dom = dom.borrow();
        let host = find_local(&dom, "shadow-disabled").expect("host");
        assert!(dom.shadow_root_of(host).is_none());
        assert!(find_local(&dom, "template").is_some());
    }

    #[test]
    fn an_existing_imperative_root_leaves_the_template_ordinary() {
        let dom = Rc::new(RefCell::new(ScriptedDom::new()));
        let policy = Rc::new(ParserPolicy::new());
        let parser = HtmlDocumentParser::new(CellAccess(Rc::clone(&dom)), policy);
        parser.push_source("<body><div id=host><script>s</script>");
        assert!(matches!(parser.resume(), ParsePause::Script(_)));
        {
            let mut dom = dom.borrow_mut();
            let host = find_local(&dom, "div").expect("host");
            dom.attach_shadow_unchecked(host, ShadowRootInit::default(), false);
        }
        parser.write(
            "<template id=ordinary shadowrootmode=open><span></span></template></div></body>",
        );
        while !matches!(parser.resume(), ParsePause::Done) {}
        parser.end();
        let dom = dom.borrow();
        let template = find_local(&dom, "template").expect("template stays ordinary");
        assert!(dom.template_contents_of(template).is_some());
    }

    #[test]
    fn the_parser_sets_the_documents_mode_from_its_doctype() {
        for (html, mode) in [
            ("<p>x", QuirksMode::Quirks),
            ("<!DOCTYPE html><p>x", QuirksMode::NoQuirks),
            (
                "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \
                 \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\"><p>x",
                QuirksMode::LimitedQuirks,
            ),
        ] {
            let (dom, _) = parse_pauses(html);
            assert_eq!(dom.borrow().quirks_mode(), mode, "{html}");
        }
    }

    fn find_local(dom: &ScriptedDom, local: &str) -> Option<NodeId> {
        let mut stack = vec![dom.document()];
        while let Some(id) = stack.pop() {
            if dom.element_name(id).is_some_and(|n| n.local == *local) {
                return Some(id);
            }
            stack.extend(dom.dom_children(id));
        }
        None
    }
}
