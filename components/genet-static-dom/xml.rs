/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use html5ever::{Attribute, LocalName, Prefix, QualName};
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use super::{StaticDocument, StaticNodeKind};

/// xml5ever consumes declarations when binding QNames. Restore those attributes
/// from start tags so the DOM also retains the authored namespace context and
/// attribute order. Stop when recovering markup causes the node streams to differ.
pub(super) fn restore_namespace_declarations(input: &str, document: &mut StaticDocument) {
    if !input.contains("xmlns") {
        return;
    }
    let mut reader = Reader::from_str(input);
    let mut version = XmlVersion::Implicit1_0;
    let mut elements = document
        .nodes
        .iter_mut()
        .filter_map(|node| match &mut node.kind {
            StaticNodeKind::Element { name, attrs, .. } => Some((name, attrs)),
            _ => None,
        });
    loop {
        let tag = match reader.read_event() {
            Ok(Event::Start(tag) | Event::Empty(tag)) => tag,
            Ok(Event::Decl(declaration)) => {
                version = declaration.xml_version().unwrap_or(version);
                continue;
            },
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        let Some((name, attrs)) = elements.next() else {
            break;
        };
        let qualified = tag.name();
        let qualified = qualified.as_ref();
        let (prefix, local) = qualified
            .split_once(':')
            .map_or((None, qualified), |(prefix, local)| (Some(prefix), local));
        if prefix != name.prefix.as_deref() || local != name.local.as_str() {
            break;
        }
        for (position, attribute) in tag.attributes().enumerate() {
            let Ok(attribute) = attribute else { continue };
            let key = attribute.key.as_ref();
            let (prefix, local) = if key == "xmlns" {
                (None, key)
            } else if let Some(local) = key.strip_prefix("xmlns:") {
                (Some(Prefix::from("xmlns")), local)
            } else {
                continue;
            };
            let Ok(value) = attribute.normalized_value(version) else {
                continue;
            };
            attrs.insert(
                position.min(attrs.len()),
                Attribute {
                    name: QualName::new(prefix, html5ever::ns!(xmlns), LocalName::from(local)),
                    value: value.as_ref().into(),
                },
            );
        }
    }
}

pub(super) fn is_well_formed(input: &str) -> bool {
    // Internal DTDs are allowed. The default resolver leaves external resources unfetched.
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = match roxmltree::Document::parse_with_options(input, options) {
        Ok(doc) => doc,
        // roxmltree 0.21 omits the built-in xml binding when resolving element
        // names. Validate the original document through EOF, since another
        // well-formedness error can follow the misreported prefix.
        Err(roxmltree::Error::UnknownNamespace(prefix, _)) if prefix == "xml" => {
            return well_formed_with_xml_prefix(input);
        },
        Err(_) => return false,
    };

    // roxmltree 0.21 normalizes an empty prefix to an absent prefix and accepts
    // declarations of the reserved xmlns prefix. Its element ranges retain the
    // original spelling, including elements expanded from internal entities.
    let needs_name_check = input.match_indices(':').any(|(at, _)| {
        input[..at].ends_with(['<', '/', ' ', '\t', '\r', '\n'])
            || (input[..at].ends_with("xmlns") && input[at..].starts_with(":xmlns"))
    });
    !needs_name_check
        || doc
            .descendants()
            .filter(|node| node.is_element())
            .all(|node| input.get(node.range()).is_some_and(valid_namespace_names))
}

fn well_formed_with_xml_prefix(input: &str) -> bool {
    // This reader takes decoded text and expects the encoding signature removed.
    let Ok(mut reader) = oxml::stream::Reader::new(input.strip_prefix('\u{feff}').unwrap_or(input))
    else {
        return false;
    };
    loop {
        match reader.next_borrowed() {
            Ok(Some(_)) => {},
            Ok(None) => return true,
            Err(_) => return false,
        }
    }
}

fn valid_namespace_names(element: &str) -> bool {
    let mut reader = Reader::from_str(element);
    let tag = match reader.read_event() {
        Ok(Event::Start(tag)) => {
            if element
                .rsplit_once('<')
                .is_some_and(|(_, end)| end.starts_with("/:"))
            {
                return false;
            }
            tag
        },
        Ok(Event::Empty(tag)) => tag,
        _ => return false,
    };
    !tag.name().as_ref().starts_with(':')
        && tag.attributes().with_checks(false).all(|attr| {
            attr.is_ok_and(|attr| {
                let name = attr.key.as_ref();
                !name.starts_with(':') && name != "xmlns:xmlns"
            })
        })
}

#[cfg(test)]
mod tests {
    use layout_dom_api::LayoutDom;

    use super::{StaticDocument, is_well_formed};

    #[test]
    fn authored_namespace_attributes_keep_their_lexical_positions() {
        let document = StaticDocument::parse_xml_checked(
            r#"<root before="1" xmlns:p="urn:p" middle="2" xmlns="urn:default" xmlns:q="urn:a&amp;b"><p:child xmlns=""/><q:other/></root>"#,
        ).unwrap();
        let root = document.document_element().unwrap();
        let attributes: Vec<_> = document
            .attributes(root)
            .map(|attribute| {
                (
                    attribute.name.prefix.as_deref(),
                    attribute.name.local.as_str(),
                    attribute.name.ns.as_str(),
                    attribute.value,
                )
            })
            .collect();
        let xmlns = "http://www.w3.org/2000/xmlns/";
        assert_eq!(
            attributes,
            [
                (None, "before", "", "1"),
                (Some("xmlns"), "p", xmlns, "urn:p"),
                (None, "middle", "", "2"),
                (None, "xmlns", xmlns, "urn:default"),
                (Some("xmlns"), "q", xmlns, "urn:a&b"),
            ]
        );
        let mut children = document.dom_children(root);
        let child = children.next().unwrap();
        assert_eq!(document.element_name(child).unwrap().ns.as_str(), "urn:p");
        assert_eq!(document.attributes(child).next().unwrap().value, "");
        let other = children.next().unwrap();
        assert_eq!(document.element_name(other).unwrap().ns.as_str(), "urn:a&b");
        assert_eq!(document.attributes(other).count(), 0);
    }

    #[test]
    fn rejects_malformed_namespace_names() {
        for xml in [
            "<:root/>",
            "<:root></root>",
            "<root></:root>",
            "<root :name='v'/>",
            "<root\n:name='v'/>",
            "<root :xmlns='urn:test'/>",
            "<root xmlns:xmlns=''/>",
            "<root xmlns:xmlns='urn:test'/>",
            "<!DOCTYPE root [<!ENTITY child \"<x :attr='v'/>\">]><root>&child;</root>",
        ] {
            assert!(!is_well_formed(xml), "{xml}");
        }
    }

    #[test]
    fn checks_only_names_in_used_markup() {
        for xml in [
            "<root xml:lang='en'/>",
            "<α xmlns='urn:n' xmlns:p='urn:p'><p:β p:γ='1' xmlns=''/></α>",
            "<root a=' :bad=&quot;xmlns:xmlns&quot;' b=\" > :x\">text :x</root>",
            "<root><!-- <x :bad=''/> --><?pi xmlns:xmlns?><![CDATA[</:root>]]>&lt;:x/></root>",
            "<!DOCTYPE r [<!ENTITY unused \"<x :attr='v'/>\">]><r/>",
            "<!DOCTYPE r [<!ENTITY used \"<p:x xmlns:p='urn:p'/>\">]><r>&used;</r>",
        ] {
            assert!(is_well_formed(xml), "{xml}");
        }
    }

    #[test]
    fn checks_the_whole_document_with_an_xml_prefixed_element() {
        for xml in [
            "<xml:x/>",
            "<xml:x xmlns:xml='http://www.w3.org/XML/1998/namespace'></xml:x>",
            "\u{feff}<?xml version='1.0'?><xml:é xml:lang='fr'/>",
            "<?xml version='1.0' encoding='utf-16'?><xml:é/>",
            "<!DOCTYPE r [<!ENTITY e '<p:x/>'>]><xml:r xmlns:p='urn:p'>&e;</xml:r>",
        ] {
            assert!(is_well_formed(xml), "{xml}");
        }
        for xml in [
            "<xml:x><p:child/></xml:x>",
            "<xml:x><child :attr='v'/></xml:x>",
            "<xml:x><child xmlns:xml='urn:wrong'/></xml:x>",
            "<xml:x><child xmlns:xmlns=''/></xml:x>",
            "<xml:x>&missing;</xml:x>",
            "<xml:x/><extra/>",
            "<!DOCTYPE r [<!ENTITY e '<p:x/>'>]><xml:r>&e;</xml:r>",
        ] {
            assert!(!is_well_formed(xml), "{xml}");
        }
    }
}
