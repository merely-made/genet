/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use quick_xml::Reader;
use quick_xml::events::Event;

pub(super) fn is_well_formed(input: &str) -> bool {
    // Internal DTDs are allowed. The default resolver leaves external resources unfetched.
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(input, options) else {
        return false;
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
    !tag.name().as_ref().starts_with(b":")
        && tag.attributes().with_checks(false).all(|attr| {
            attr.is_ok_and(|attr| {
                let name = attr.key.as_ref();
                !name.starts_with(b":") && name != b"xmlns:xmlns"
            })
        })
}

#[cfg(test)]
mod tests {
    use super::is_well_formed;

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
}
