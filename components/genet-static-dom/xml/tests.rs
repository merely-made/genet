use html5ever::ns;
use layout_dom_api::{LayoutDom, NodeKind};

use super::{XmlError, XmlEvent, XmlLimits, XmlReader};
use crate::StaticDocument;

fn events(source: &str) -> Result<Vec<XmlEvent>, XmlError> {
    let mut reader = XmlReader::new(source, XmlLimits::default());
    std::iter::from_fn(|| reader.next_event().transpose()).collect()
}

fn outline(source: &str) -> String {
    events(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"))
        .into_iter()
        .map(|event| match event {
            XmlEvent::Doctype {
                name,
                public_id,
                system_id,
            } => format!("!{name}|{public_id}|{system_id};"),
            XmlEvent::StartElement { name, attributes } => {
                let attributes: String = attributes
                    .iter()
                    .map(|attribute| {
                        let prefix = attribute.name.prefix.as_deref();
                        let prefix = prefix.map_or(String::new(), |prefix| format!("{prefix}:"));
                        format!(" {prefix}{}={:?}", attribute.name.local, &*attribute.value)
                    })
                    .collect();
                format!("<{}{attributes}>", name.local)
            },
            XmlEvent::EndElement => "</>".into(),
            XmlEvent::Text(text) => format!("{text:?}"),
            XmlEvent::CdataSection(text) => format!("[{text}]"),
            XmlEvent::Comment(text) => format!("({text})"),
            XmlEvent::ProcessingInstruction { target, data } => format!("?{target}|{data};"),
        })
        .collect()
}

fn fault(source: &str) -> XmlError {
    match events(source) {
        Ok(events) => panic!("{source} should not be well formed, got {events:?}"),
        Err(error) => error,
    }
}

#[test]
fn reports_markup_in_document_order() {
    assert_eq!(
        outline(
            "<?xml version='1.0' encoding='utf-8' standalone='no' ?>\n<!-- a -->\
             <?style href='x' ?><!DOCTYPE r PUBLIC '-//X//\n  Y//EN' \"u\">\n\
             <r a='1' b = \"2\"><!--c-->t<![CDATA[<&]]>u<?p?></r >\n<!--z-->\n"
        ),
        "( a )?style|href='x' ;!r|-//X// Y//EN|u;<r a=\"1\" b=\"2\">(c)\"t\"[<&]\"u\"?p|;</>(z)"
    );
}

#[test]
fn text_joins_across_references_and_line_endings_are_normalized() {
    assert_eq!(
        outline("<r a='x\r\ny\tz&#10;&#x41;'>a&amp;b&#65;\r\nc\rd&#13;</r>"),
        "<r a=\"x y z\\nA\">\"a&bA\\nc\\nd\\r\"</>"
    );
}

#[test]
fn rejects_what_is_not_well_formed() {
    for source in [
        "",
        " ",
        "text",
        "<r>",
        "<r></s>",
        "<r/><s/>",
        "<r/>text",
        "&amp;<r/>",
        "<r><a></r></a>",
        "</r>",
        "<r a='1' a='2'/>",
        "<r a='1'b='2'/>",
        "<r a=1/>",
        "<r a/>",
        "<r a='<'/>",
        "<r a='&#60;' b='&lt'/>",
        "<r>]]></r>",
        "<r>&</r>",
        "<r>& amp;</r>",
        "<r>&nbsp;</r>",
        "<r>&#0;</r>",
        "<r>&#xD800;</r>",
        "<r>&#x;</r>",
        "<r>&#xFFFF;</r>",
        "<r>\u{1}</r>",
        "<r><!-- a -- b --></r>",
        "<r><!-- a ---></r>",
        "<r><!-- a</r>",
        "<r><![CDATA[ a</r>",
        "<r><?xml version='1.0'?></r>",
        "<r><?p:q?></r>",
        " <?xml version='1.0'?><r/>",
        "<?xml?><r/>",
        "<?xml version='2.0'?><r/>",
        "<?xml version='1.0' standalone='maybe'?><r/>",
        "<?xml version='1.0' encoding='-'?><r/>",
        "<?xml encoding='utf-8'?><r/>",
        "<?xml version='1.0'standalone='yes'?><r/>",
        "<r/><!DOCTYPE r>",
        "<!DOCTYPE r><!DOCTYPE r><r/>",
        "<!doctype r><r/>",
        "<!DOCTYPE r [><r/>",
        "<1/>",
        "< r/>",
        "<r / >",
    ] {
        fault(source);
    }
}

#[test]
fn resolves_and_checks_namespaces() {
    let document = StaticDocument::parse_xml_checked(
        r#"<root before="1" xmlns:p="urn:p" middle="2" xmlns="urn:default" xmlns:q="urn:a&amp;b"><p:child xmlns="" p:x="" xml:lang="en"/><q:other/></root>"#,
    )
    .unwrap();
    let root = document.document_element().unwrap();
    let names = |id| -> Vec<_> {
        document
            .attributes(id)
            .map(|attribute| {
                let name = attribute.name;
                (
                    name.prefix.as_deref(),
                    &*name.local,
                    &*name.ns,
                    attribute.value,
                )
            })
            .collect()
    };
    let xmlns = &*ns!(xmlns);
    assert_eq!(
        names(root),
        [
            (None, "before", "", "1"),
            (Some("xmlns"), "p", xmlns, "urn:p"),
            (None, "middle", "", "2"),
            (None, "xmlns", xmlns, "urn:default"),
            (Some("xmlns"), "q", xmlns, "urn:a&b"),
        ]
    );
    let children: Vec<_> = document.dom_children(root).collect();
    assert_eq!(&*document.element_name(children[0]).unwrap().ns, "urn:p");
    assert_eq!(
        names(children[0]),
        [
            (None, "xmlns", xmlns, ""),
            (Some("p"), "x", "urn:p", ""),
            (Some("xml"), "lang", &*ns!(xml), "en"),
        ]
    );
    assert_eq!(&*document.element_name(children[1]).unwrap().ns, "urn:a&b");

    for source in [
        "<p:r/>",
        "<r p:a=''/>",
        "<:r/>",
        "<r:/>",
        "<a:b:c xmlns:a='u'/>",
        "<r :a=''/>",
        "<r :xmlns='u'/>",
        "<r xmlns:p=''/>",
        "<r xmlns:xmlns='u'/>",
        "<r xmlns:xml='u'/>",
        "<r xmlns:p='http://www.w3.org/XML/1998/namespace'/>",
        "<r xmlns='http://www.w3.org/2000/xmlns/'/>",
        "<xmlns:r/>",
        "<r xmlns:a='u' xmlns:b='u' a:x='' b:x=''/>",
        "<r><p:a xmlns:p='u'/><p:b/></r>",
        "<r xmlns:p='u' p:1=''/>",
    ] {
        fault(source);
    }
    for source in [
        "<xml:r/>",
        "<r xmlns:xml='http://www.w3.org/XML/1998/namespace'/>",
        "<r xmlns:a='u' a:x='' x=''/>",
        "<α xmlns='urn:n' xmlns:p='urn:p'><p:β p:γ='1' xmlns=''/></α>",
        "\u{feff}<?xml version='1.0'?><xml:é xml:lang='fr'/>",
    ] {
        outline(source);
    }
}

#[test]
fn expands_entities_declared_in_the_internal_subset() {
    assert_eq!(
        outline(
            "<!DOCTYPE r [<!ENTITY a 'A&b;'><!ENTITY b \"<i x='&c;'>B</i>&#38;amp;\">\
             <!ENTITY c 'C\n&#10;'><!ENTITY a 'ignored'>\
             <!ENTITY % d \"<!ENTITY e 'E'>\">%d;\
             <!ENTITY ext SYSTEM 'x'><!ENTITY pic SYSTEM 'x' NDATA gif>]>\
             <r>1&a;2&e;&ext;</r>"
        ),
        "!r||;<r>\"1A\"<i x=\"C  \">\"B\"</>\"&2E\"</>"
    );
    for source in [
        "<!DOCTYPE r [<!ENTITY a '&b;'><!ENTITY b '&a;'>]><r>&a;</r>",
        "<!DOCTYPE r [<!ENTITY a '&b;'><!ENTITY b '&a;'>]><r x='&a;'/>",
        "<!DOCTYPE r [<!ENTITY a '<b>'>]><r>&a;</b></r>",
        "<!DOCTYPE r [<!ENTITY a '</r><r>'>]><r>&a;</r>",
        "<!DOCTYPE r [<!ENTITY a '<b/>'>]><r x='&a;'/>",
        "<!DOCTYPE r [<!ENTITY a SYSTEM 'x'>]><r x='&a;'/>",
        "<!DOCTYPE r [<!ENTITY a SYSTEM 'x' NDATA n>]><r>&a;</r>",
        "<!DOCTYPE r [<!ENTITY a '%b;'>]><r/>",
        "<!DOCTYPE r [<!ENTITY a '&#0;'>]><r/>",
        "<!DOCTYPE r [<!ENTITY a '<p:x/>'>]><r>&a;</r>",
        "<!DOCTYPE r [%missing;]><r/>",
        "<!DOCTYPE r [<!ENTITY a 'x'>]><r>&b;</r>",
    ] {
        fault(source);
    }
}

#[test]
fn undeclared_entities_are_skipped_only_when_a_declaration_may_be_unread() {
    assert_eq!(
        outline("<!DOCTYPE r SYSTEM 'x.dtd'><r a='1&e;2'>a&e;b</r>"),
        "!r||x.dtd;<r a=\"12\">\"ab\"</>"
    );
    for (source, expected) in [
        (
            "<!DOCTYPE r SYSTEM 'x'><r>\na&e;b&f;</r>",
            Some(("`e`", 2, 5)),
        ),
        ("<!DOCTYPE r SYSTEM 'x'><r a='&e;'/>", Some(("`e`", 1, 36))),
        (
            "<!DOCTYPE r SYSTEM 'x' [<!ENTITY e SYSTEM 'y'>]><r>&e;</r>",
            None,
        ),
        ("<r>&amp;</r>", None),
    ] {
        let mut reader = XmlReader::new(source, XmlLimits::default());
        while reader.next_event().expect(source).is_some() {}
        let notice = reader.take_notice();
        assert_eq!(
            notice.as_ref().map(|notice| (notice.line, notice.column)),
            expected.map(|(_, line, column)| (line, column)),
            "{source}"
        );
        if let (Some(notice), Some((name, ..))) = (notice, expected) {
            assert!(notice.message.contains(name), "{notice}");
        }
    }
    fault("<?xml version='1.0' standalone='yes'?><!DOCTYPE r SYSTEM 'x.dtd'><r>&e;</r>");
}

#[test]
fn xhtml_public_identifiers_bring_the_html_entities() {
    let doctype = "<!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Strict//EN' 'x'>";
    assert_eq!(
        outline(&format!(
            "{doctype}<r a='&nbsp;'>&eacute;&NotEqualTilde;&lt;&bogus;</r>"
        )),
        "!html|-//W3C//DTD XHTML 1.0 Strict//EN|x;<r a=\"\\u{a0}\">\"é\u{2242}\\u{338}<\"</>"
    );
    fault("<!DOCTYPE html><r>&nbsp;</r>");
}

#[test]
fn applies_attribute_declarations() {
    assert_eq!(
        outline(
            "<!DOCTYPE r [<!ELEMENT r (#PCDATA|s)*><!ELEMENT s (a?,(b|c)+,d*)>\
             <!NOTATION n PUBLIC 'p'><!ATTLIST r id ID #REQUIRED k (x|y) 'x' \
             t NMTOKENS #IMPLIED xmlns CDATA #FIXED 'urn:r' v CDATA ' &#38; '>]>\
             <r id=' i ' t='  a   b '/>"
        ),
        "!r||;<r id=\"i\" t=\"a b\" k=\"x\" xmlns=\"urn:r\" v=\" & \"></>"
    );
    for source in [
        "<!DOCTYPE r [<!ELEMENT r (a,b|c)>]><r/>",
        "<!DOCTYPE r [<!ELEMENT r (#PCDATA|a)>]><r/>",
        "<!DOCTYPE r [<!ELEMENT r (a>]><r/>",
        "<!DOCTYPE r [<!ATTLIST r a>]><r/>",
        "<!DOCTYPE r [<!ATTLIST r a CDATA '<'>]><r/>",
        "<!DOCTYPE r [<!OTHER>]><r/>",
    ] {
        fault(source);
    }
}

#[test]
fn entity_expansion_is_bounded() {
    let mut source = String::from("<!DOCTYPE r [<!ENTITY e0 'xxxxxxxxxx'>");
    for level in 1..12 {
        let previous = format!("&e{};", level - 1).repeat(10);
        source.push_str(&format!("<!ENTITY e{level} '{previous}'>"));
    }
    source.push_str("]><r>&e11;</r>");
    let error = fault(&source);
    assert!(error.message.contains("allowed size"), "{error}");

    let mut deep = String::from("<!DOCTYPE r [<!ENTITY e0 'x'>");
    for level in 1..100 {
        deep.push_str(&format!("<!ENTITY e{level} '&e{};'>", level - 1));
    }
    deep.push_str("]><r a='&e99;'/>");
    fault(&deep);
}

#[test]
fn declared_attributes_count_towards_the_expanded_size() {
    let rules: String = (0..1_000).map(|n| format!(" a{n} CDATA 'v'")).collect();
    let page = |elements| {
        let body = "<e/>".repeat(elements);
        format!("<!DOCTYPE r [<!ATTLIST e{rules}>]><r>{body}</r>")
    };
    assert_eq!(events(&page(3)).expect("a small document").len(), 9);
    let error = fault(&page(20_000));
    assert!(error.message.contains("allowed size"), "{error}");
}

#[test]
fn nesting_is_bounded() {
    let page = |depth| "<a>".repeat(depth) + &"</a>".repeat(depth);
    let limits = XmlLimits {
        element_depth: 100,
        ..XmlLimits::default()
    };
    let read = |source: &str| {
        let mut reader = XmlReader::new(source, limits);
        std::iter::from_fn(|| reader.next_event().transpose()).collect::<Result<Vec<_>, _>>()
    };
    assert_eq!(read(&page(100)).expect("at the limit").len(), 200);
    let error = read(&page(101)).expect_err("past the limit");
    assert!(error.message.contains("more than 100 deep"), "{error}");
}

#[test]
fn errors_point_at_the_place_in_the_document() {
    let error = fault("<r>\r\n  <a>é</b>\n</r>");
    assert_eq!((error.line, error.column), (2, 11));
    let error = fault("<!DOCTYPE r [<!ENTITY a '\n\n<b>'>]><r>&a;</r>");
    assert_eq!((error.line, error.column), (3, 14));
}

#[test]
fn a_faulty_document_keeps_what_was_read() {
    let (document, error) = StaticDocument::parse_xml_reporting("<r><a>x</a><b></r>");
    assert!(error.is_some());
    let root = document.document_element().unwrap();
    assert_eq!(document.dom_children(root).count(), 2);
    assert!(StaticDocument::parse_xml_checked("<r><b></r>").is_err());
}

#[test]
fn text_before_an_error_is_read_once_and_the_error_follows() {
    let mut reader = XmlReader::new("<r>a&amp;b & c</r>", XmlLimits::default());
    assert!(matches!(
        reader.next_event(),
        Ok(Some(XmlEvent::StartElement { .. }))
    ));
    assert_eq!(reader.next_event(), Ok(Some(XmlEvent::Text("a&b ".into()))));
    assert!(reader.next_event().is_err());
    assert_eq!(reader.next_event(), Ok(None));
}

#[test]
fn a_fragment_uses_the_bindings_it_is_given() {
    let bindings = [
        (None, "urn:d"),
        (Some("p"), "urn:p"),
        (Some("xml"), "ignored"),
    ];
    let parse = |source| StaticDocument::parse_xml_fragment(source, bindings);
    let fragment = parse("a<b/><p:c/><![CDATA[d]]>").unwrap();
    let children: Vec<_> = fragment.dom_children(fragment.document()).collect();
    let kinds: Vec<_> = children.iter().map(|id| fragment.kind(*id)).collect();
    assert_eq!(
        kinds,
        [
            NodeKind::Text,
            NodeKind::Element,
            NodeKind::Element,
            NodeKind::CdataSection
        ]
    );
    assert_eq!(&*fragment.element_name(children[1]).unwrap().ns, "urn:d");
    assert_eq!(&*fragment.element_name(children[2]).unwrap().ns, "urn:p");
    assert_eq!(
        parse("").unwrap().dom_children(fragment.document()).count(),
        0
    );
    for source in [
        "</b>",
        "<b>",
        "</genet-fragment><x/>",
        "&nbsp;",
        "<!DOCTYPE r>",
        "<q:x/>",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
}

#[test]
fn template_contents_and_instructions_reach_the_tree() {
    let document = StaticDocument::parse_xml_checked(
        "<?xml-stylesheet href='a.css'?><html xmlns='http://www.w3.org/1999/xhtml'>\
         <template shadowrootmode='open'><b/></template></html>",
    )
    .unwrap();
    assert!(!document.is_html());
    let instruction = document.dom_children(document.document()).next().unwrap();
    assert_eq!(
        document.processing_instruction_target(instruction),
        Some("xml-stylesheet")
    );
    assert!(document.element_name(instruction).is_none());
    assert_eq!(document.text(instruction), Some("href='a.css'"));
    let template = document
        .dom_children(document.document_element().unwrap())
        .next()
        .unwrap();
    assert_eq!(document.dom_children(template).count(), 0);
    let contents = document.template_contents(template).unwrap();
    assert_eq!(document.dom_children(contents).count(), 1);
}
