// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use html5ever::tokenizer::TokenOrigin;
use source_splice::{PieceOrigin, SourceFileKey};

use super::*;
use crate::html_authoring::{HtmlElementOrigin, HtmlTextMap, parse_script_free_html};
use crate::html_authoring::{HtmlSourceJoin, HtmlTokenRecord};
use crate::html_source::decode_html_document_with_map;

#[test]
fn foreign_names_and_nested_attribute_references_keep_source_explanations() {
    use source_splice::PieceRole;
    use std::rc::Rc;

    let raw = "<!doctype html><svg><lineargradient data-x='&amp;'></lineargradient></svg>";
    let decoded = Rc::new(decode_html_document_with_map(
        raw.as_bytes(),
        None,
        Default::default(),
    ));
    let parsed = parse_script_free_html(decoded.clone());
    let gradient = parsed
        .elements
        .iter()
        .find_map(|(node, _)| {
            (parsed.dom.element_name(node)?.local.as_str() == "linearGradient").then_some(node)
        })
        .unwrap();
    let file = SourceFileKey(7);
    let pieces = parsed.piece_ledger(file, &decoded, raw.len()).unwrap();
    assert!(pieces.iter().any(|piece| {
        matches!(&piece.origin, PieceOrigin::Source { bytes, tree_difference: Some(reason) }
            if &raw[bytes.clone()] == "lineargradient" && reason.contains("foreign element name"))
    }));
    let references = parsed
        .attribute_character_references(file, &decoded, gradient, 0)
        .unwrap();
    assert_eq!(references.len(), 1);
    assert_eq!(references[0].role, PieceRole::HtmlCharRef);
    assert!(
        matches!(&references[0].origin, PieceOrigin::Source { bytes, .. } if &raw[bytes.clone()] == "&amp;")
    );
}

#[test]
fn text_carets_follow_actual_parser_merges_and_foster_parenting() {
    use std::rc::Rc;

    let raw =
        "<!doctype html><p>same</ignore>same</p><table>at&amp;table<tr><td>X</td></tr>tail</table>";
    let decoded = Rc::new(decode_html_document_with_map(
        raw.as_bytes(),
        None,
        Default::default(),
    ));
    let parsed = parse_script_free_html(decoded.clone());
    let find_text = |value| {
        let mut pending = vec![parsed.dom.document()];
        loop {
            let node = pending.pop().expect("parsed text");
            if parsed.dom.text(node) == Some(value) {
                break node;
            }
            pending.extend(parsed.dom.dom_children(node));
        }
    };
    let duplicated = parsed.text_map(&decoded, find_text("samesame")).unwrap();
    let first = raw.find("same").unwrap();
    let second = raw.rfind("same").unwrap();
    assert_eq!(duplicated.to_source(1).unwrap().byte, first + 1);
    assert_eq!(duplicated.to_source(5).unwrap().byte, second + 1);
    assert_eq!(duplicated.to_dom(second + 2), Some(6));
    let fostered = parsed
        .text_map(&decoded, find_text("at&tabletail"))
        .unwrap();
    let reference = raw.find("&amp;").unwrap();
    let tail = raw.find("tail").unwrap();
    assert_eq!(
        fostered.to_source(2).unwrap().piece,
        reference..reference + 5
    );
    assert_eq!(fostered.to_source(9).unwrap().byte, tail + 1);
    assert_eq!(fostered.to_dom(tail + 1), Some(9));
}

struct Arena(RefCell<ScriptedDom>);

impl DomAccess for Arena {
    fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

#[test]
fn source_chunk_origins_survive_script_pause_reclaim_and_a_written_open_tag() {
    let records = Rc::new(RefCell::new(Vec::new()));
    let capture = records.clone();
    let parser = DocumentParser::new(
        Arena(RefCell::new(ScriptedDom::new())),
        Rc::new(ParserPolicy::default()),
    )
    .with_token_source(move |token, source| {
        if let Token::TagToken(tag) = token {
            capture
                .borrow_mut()
                .push((tag.name.to_string(), source.clone()));
        }
    });
    let source = "<script></script><p>body</p><aside>tail</aside>";
    parser.push_source(source);
    assert!(matches!(parser.resume(), ParsePause::Script(_)));
    parser.write_at_insertion_point("<written");
    assert!(!parser.pump_written());
    assert!(matches!(parser.resume(), ParsePause::Done));
    parser.end();

    let records = records.borrow();
    assert_eq!(records[0].1.extent, Some(0..8));
    assert_eq!(records[1].1.extent, Some(8..17));
    assert_eq!(records[2].0, "written<p");
    assert_eq!(records[2].1.origin, TokenOrigin::Mixed);
    assert_eq!(records[2].1.extent, None);
    let aside = records.iter().find(|(name, _)| name == "aside").unwrap();
    assert_eq!(&source[aside.1.extent.clone().unwrap()], "<aside>");
}

fn record_tokens(source: &str, write: Option<&str>) -> Vec<HtmlTokenRecord> {
    let records = Rc::new(RefCell::new(Vec::new()));
    let capture = records.clone();
    let parser = DocumentParser::new(
        Arena(RefCell::new(ScriptedDom::new())),
        Rc::new(ParserPolicy::default()),
    )
    .with_token_source(move |token, source| {
        if let Some(record) = HtmlTokenRecord::observe(token, source) {
            capture.borrow_mut().push(record);
        }
    });
    parser.push_source(source);
    assert!(matches!(parser.resume(), ParsePause::Script(_)));
    if let Some(write) = write {
        parser.write_at_insertion_point(write);
        assert!(!parser.pump_written());
    }
    assert!(matches!(parser.resume(), ParsePause::Done));
    parser.end();
    Rc::try_unwrap(records).unwrap().into_inner()
}

#[test]
fn divergence_from_written_unclosed_tag_never_reattaches_later_file_ranges() {
    let source = "<script></script><p>body</p><aside>tail</aside>";
    let decoded = decode_html_document_with_map(source.as_bytes(), None, Default::default());
    let file = SourceFileKey(0);
    let dry = record_tokens(source, None);
    let live = record_tokens(source, Some("<written"));
    let mut join = HtmlSourceJoin::new(&dry);
    let mut pieces = Vec::new();
    for token in &live {
        join.project(token, file, &decoded, &mut pieces);
    }
    assert_eq!(join.first_difference(), Some(2));
    assert!(
        pieces[..2]
            .iter()
            .all(|piece| matches!(piece.origin, PieceOrigin::Source { .. }))
    );
    assert!(pieces[2..].iter().all(|piece| matches!(&piece.origin,
        PieceOrigin::Unmapped { reason } if reason.as_ref().contains("diverged"))));
}

#[test]
fn text_and_attribute_offsets_use_original_file_bytes_including_bom() {
    let html = "<script></script><div data-note='a\r\n&amp;é'>A\r\né&NotEqualTilde;Z</div>";
    let original = format!("\u{feff}{html}");
    let decoded = decode_html_document_with_map(original.as_bytes(), None, Default::default());
    let records = record_tokens(html, None);
    let text = HtmlTextMap::text(&decoded, &records[3..records.len() - 1], "A\né≂̸Z").unwrap();
    let character_reference = original.find("&NotEqualTilde;").unwrap();
    let amp = original.find("&amp;").unwrap();
    let caret = text.to_source(4).unwrap();
    assert_eq!(caret.byte, character_reference);
    assert_eq!(&original[caret.piece], "&NotEqualTilde;");
    let inside_reference = text.to_source(7).unwrap();
    assert_eq!(inside_reference.byte, character_reference);
    assert!(!inside_reference.editable);
    assert_eq!(text.to_dom(character_reference + 1), None);
    assert_eq!(
        text.to_dom(character_reference + "&NotEqualTilde;".len()),
        Some(9)
    );
    let newline = text.to_source(1).unwrap();
    assert_eq!(&original[newline.piece], "\r\n");
    assert_eq!(text.to_dom(newline.byte + 1), None);
    assert_eq!(text.to_dom(newline.byte + 2), Some(2));
    let attribute = HtmlTextMap::attribute(&decoded, &records[2], 0, "a\n&é").unwrap();
    assert_eq!(attribute.to_source(2).unwrap().byte, amp);
    assert_eq!(attribute.to_dom(amp + 5), Some(3));
    assert!(HtmlTextMap::attribute(&decoded, &records[2], 0, "script rewrote this").is_none());
}

#[test]
fn implied_elements_use_the_triggering_token_and_write_visibly() {
    use layout_dom_api::LayoutDom;
    use source_splice::{Source, SourceRevision};

    let raw = "<!doctype html><table><tr><td>one</table><p>first<p>next";
    let decoded = Rc::new(decode_html_document_with_map(
        raw.as_bytes(),
        None,
        Default::default(),
    ));
    let result = parse_script_free_html(decoded.clone());
    let find = |tag: &str| {
        result
            .elements
            .iter()
            .find(|(node, _)| {
                result.dom.is_live(*node)
                    && result
                        .dom
                        .element_name(*node)
                        .is_some_and(|name| name.local.as_str() == tag)
            })
            .map(|(_, source)| source)
            .unwrap()
    };
    let tbody = find("tbody");
    let open = raw.find("<tr>").unwrap();
    assert!(matches!(tbody.origin, HtmlElementOrigin::Implied { at: Some(at), .. } if at == open));
    assert_eq!(tbody.implied_end, raw.find("</table>"));
    let base = Source {
        file: SourceFileKey(1),
        revision: SourceRevision(7),
        bytes: raw.as_bytes(),
    };
    let write = tbody.write_tag(base, &decoded, "tbody").unwrap();
    assert_eq!(
        write.apply(base).unwrap().bytes(),
        b"<!doctype html><table><tbody><tr><td>one</tbody></table><p>first<p>next"
    );

    let first = raw.find("<p>").unwrap();
    let first_p = result.elements.iter().map(|(_, source)| source).find(|source| {
        matches!(&source.origin, HtmlElementOrigin::Token { start } if start.start == first)
    }).unwrap();
    let insert = first_p.insert_after(base, &decoded, "p", "<hr>").unwrap();
    assert_eq!(
        insert.apply(base).unwrap().bytes(),
        b"<!doctype html><table><tr><td>one</table><p>first</p><hr><p>next"
    );
}
