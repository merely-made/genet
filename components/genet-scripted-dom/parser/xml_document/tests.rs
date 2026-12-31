use super::*;

const XHTML: &str = "http://www.w3.org/1999/xhtml";

fn parser(source: &str) -> (Rc<RefCell<ScriptedDom>>, XmlDocumentParser<Owned>) {
    let dom = Rc::new(RefCell::new(ScriptedDom::new()));
    let parser = XmlDocumentParser::new(Owned(dom.clone()), Rc::default());
    parser.push_source(source);
    (dom, parser)
}

fn parse(source: &str) -> ScriptedDom {
    let format = DocumentFormat::from_content_type(Some("application/xhtml+xml"));
    ScriptedDom::from_document_source(source, format)
}

fn children(dom: &ScriptedDom, node: NodeId) -> Vec<NodeId> {
    dom.dom_children(node).collect()
}

fn local(dom: &ScriptedDom, node: NodeId) -> String {
    dom.element_name(node)
        .map_or_else(String::new, |name| name.local.to_string())
}

#[test]
fn html_and_svg_scripts_pause_at_their_end_tags() {
    let (dom, parser) = parser(
        "<r xmlns:h='http://www.w3.org/1999/xhtml' xmlns:s='http://www.w3.org/2000/svg'>\
         <h:script>one</h:script><script>plain</script><s:script href='x.js'/><after/></r>",
    );
    let ParsePause::Script(first) = parser.resume() else {
        panic!("the HTML script pauses the parser");
    };
    {
        let dom = dom.borrow();
        let text = children(&dom, first);
        assert_eq!(dom.text(text[0]), Some("one"));
        let root = dom.parent(first).unwrap();
        assert_eq!(children(&dom, root), [first]);
    }
    let ParsePause::Script(second) = parser.resume() else {
        panic!("the SVG script pauses the parser");
    };
    assert_ne!(first, second);
    assert_eq!(parser.resume(), ParsePause::Done);
    let dom = dom.borrow();
    let root = dom.parent(first).unwrap();
    let names: Vec<_> = children(&dom, root)
        .iter()
        .map(|&node| local(&dom, node))
        .collect();
    assert_eq!(names, ["script", "script", "script", "after"]);
}

#[test]
fn the_document_keeps_its_format_and_every_kind_of_node() {
    let dom = parse(
        "<?xml version='1.0'?><!DOCTYPE html><?style now?>\
         <html xmlns='http://www.w3.org/1999/xhtml'><!--note--><![CDATA[a<b]]>c</html>",
    );
    let document = dom.document();
    assert!(!dom.is_html_document());
    assert_eq!(
        dom.document_format(document).content_type,
        "application/xhtml+xml"
    );
    let kinds: Vec<_> = children(&dom, document)
        .iter()
        .map(|&node| dom.kind(node))
        .collect();
    assert_eq!(
        kinds,
        [
            NodeKind::Doctype,
            NodeKind::ProcessingInstruction,
            NodeKind::Element
        ]
    );
    let root = children(&dom, document)[2];
    let content = children(&dom, root);
    assert_eq!(
        content
            .iter()
            .map(|&node| dom.kind(node))
            .collect::<Vec<_>>(),
        [NodeKind::Comment, NodeKind::CdataSection, NodeKind::Text]
    );
    assert_eq!(dom.text(content[1]), Some("a<b"));
}

#[test]
fn template_children_go_into_the_template_contents() {
    let dom = parse(&format!("<template xmlns='{XHTML}'><p>in</p></template>"));
    let template = children(&dom, dom.document())[0];
    assert!(children(&dom, template).is_empty());
    let contents = dom.template_contents(template).unwrap();
    assert_eq!(local(&dom, children(&dom, contents)[0]), "p");
}

#[test]
fn an_error_is_shown_before_what_was_already_read() {
    let dom = parse(&format!(
        "<html xmlns='{XHTML}'><body><p>kept</p><b></i></body></html>"
    ));
    let root = children(&dom, dom.document())[0];
    let content = children(&dom, root);
    assert_eq!(local(&dom, content[0]), "parsererror");
    assert_eq!(local(&dom, content[1]), "body");
    let message = dom.text(children(&dom, content[0])[0]).unwrap();
    assert!(message.contains("line 1"), "{message}");
}

#[test]
fn an_error_in_a_foreign_document_is_shown_in_an_html_page() {
    let dom = parse("<svg xmlns='http://www.w3.org/2000/svg'><g></svg>");
    let page = children(&dom, dom.document())[0];
    assert_eq!(local(&dom, page), "html");
    let body = children(&dom, page)[0];
    let names: Vec<_> = children(&dom, body)
        .iter()
        .map(|&node| local(&dom, node))
        .collect();
    assert_eq!(names, ["parsererror", "svg"]);
}

#[test]
fn a_document_with_no_root_shows_only_the_error() {
    let dom = parse("");
    let page = children(&dom, dom.document())[0];
    let body = children(&dom, page)[0];
    assert_eq!(local(&dom, children(&dom, body)[0]), "parsererror");
}

#[test]
fn the_parser_waits_while_a_defined_element_is_built() {
    let (dom, parser) = parser(&format!("<x-a xmlns='{XHTML}' id='a'><x-b/><x-c/></x-a>"));
    let policy = parser.policy().clone();
    policy.set_definitions(
        ["x-a", "x-c"].map(|name| (crate::ElementRegistry::Global, name.to_owned(), false)),
    );
    assert_eq!(parser.resume(), ParsePause::Created);
    let handle = policy.next_creation().expect("x-a waits");
    assert_eq!(local(&dom.borrow(), handle), "x-a");
    let made = {
        let dom = &mut *dom.borrow_mut();
        assert!(children(dom, dom.document()).is_empty());
        let name = dom.element_name(handle).expect("a name").clone();
        let made = dom.create_element(name);
        policy.settle_creation(dom, made);
        policy.insert_creation(dom);
        assert_eq!(children(dom, dom.document()), [made]);
        made
    };
    assert_eq!(parser.resume(), ParsePause::Created);
    let last = policy.next_creation().expect("x-c waits");
    policy.settle_creation(&mut dom.borrow_mut(), last);
    policy.insert_creation(&mut dom.borrow_mut());
    assert_eq!(parser.resume(), ParsePause::Done);
    let dom = dom.borrow();
    let names: Vec<_> = children(&dom, made).iter().map(|&node| local(&dom, node)).collect();
    assert_eq!(names, ["x-b", "x-c"]);
}

#[test]
fn a_missing_entity_is_reported_over_the_whole_page() {
    let (dom, parser) = parser(
        "<!DOCTYPE html SYSTEM 'x.dtd'><html xmlns='http://www.w3.org/1999/xhtml'>\
         <p>a&nope;b</p></html>",
    );
    assert_eq!(parser.resume(), ParsePause::Done);
    assert_eq!(parser.resume(), ParsePause::Done);
    let dom = dom.borrow();
    let root = children(&dom, dom.document())[1];
    let content = children(&dom, root);
    let names: Vec<_> = content.iter().map(|&node| local(&dom, node)).collect();
    assert_eq!(names, ["parsererror", "p"]);
    assert!(dom.child_text_content(content[0]).contains("`nope`"));
    assert_eq!(dom.child_text_content(content[1]), "ab");
}

#[test]
fn a_page_nested_too_deeply_is_cut_short() {
    let open = "<a xmlns='http://www.w3.org/1999/xhtml'>";
    let page = |depth| parse(&(open.repeat(depth) + &"</a>".repeat(depth)));
    let depth = |dom: &ScriptedDom| {
        let deepest = |&node: &NodeId| dom.dom_children(node).last();
        std::iter::successors(Some(dom.document()), deepest).count() - 1
    };
    assert_eq!(depth(&page(512)), 512);
    let cut = page(513);
    assert_eq!(depth(&cut), 512);
    let root = children(&cut, cut.document())[0];
    assert_eq!(local(&cut, children(&cut, root)[0]), "parsererror");
}

#[test]
#[should_panic(expected = "whole source at once")]
fn source_cannot_arrive_after_reading_starts() {
    let (_, parser) = parser("<r/>");
    parser.resume();
    parser.push_source("<!-- late -->");
}
