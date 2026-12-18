// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn livery_find_spans_inline_sources_and_selects_the_whole_phrase() {
    let mut boxed = spawn_site(
        "https://example.test/",
        Some(
            "<p>Hello <a href='/big'><b>big</b></a> world</p>\
             <div style='height: 1000px'></div><h2>BIG <em>WO</em>RLD</h2>",
        ),
    );
    let session = livery(&mut boxed);
    session.frame(400, 300);
    let query = DocumentFindQuery::new("big world");
    let results = session.document_find(&query).unwrap();
    assert_eq!(results.count, 2);
    assert_eq!(results.matches[0].role.as_deref(), Some("paragraph"));
    assert_eq!(results.matches[0].label, "Hello big world");
    let selection = session.document().text_selection().unwrap();
    assert_eq!(selection.text, "big world");
    assert_eq!(session.selected_text().as_deref(), Some("big world"));
    assert_eq!(selection.source_nodes.len(), 2);
    assert!(!selection.rects.is_empty());
    assert!(session.document().text_target("BIG world").is_some());

    let next = session
        .document_find_step(DocumentFindDirection::Next)
        .unwrap();
    assert_eq!(next.current, Some(1));
    assert_eq!(
        next.current_match().unwrap().role.as_deref(),
        Some("heading")
    );
    assert_eq!(
        session.document().text_selection().unwrap().text,
        "BIG WORLD"
    );
    assert!(session.document().scroll().1 > 0.0);
    let back = session
        .document_find_step(DocumentFindDirection::Previous)
        .unwrap();
    assert_eq!(back.current, Some(0));
    assert_eq!(
        session.document().text_selection().unwrap().text,
        "big world"
    );

    let exact = DocumentFindQuery {
        match_case: true,
        ..query
    };
    assert_eq!(session.document_find(&exact).unwrap().count, 1);
    session.clear_document_find().unwrap();
    assert!(session.document().text_selection().is_none());
}

#[test]
fn livery_find_preserves_unicode_offsets_and_inline_boundaries() {
    let mut boxed = spawn_site(
        "https://example.test/",
        Some(
            "<p>雪<b>Ké</b><i>猫</i>! <b>Ké</b><i>猫</i>?</p>\
             <p>split</p><p>words</p><p style='display:none'>invisible</p>",
        ),
    );
    let session = livery(&mut boxed);
    session.frame(400, 300);
    let result = session
        .document_find(&DocumentFindQuery::new("KÉ猫"))
        .unwrap();
    assert_eq!(result.count, 2);
    for _ in 0..2 {
        let selection = session.document().text_selection().unwrap();
        assert_eq!(selection.text, "Ké猫");
        assert_eq!(selection.range.anchor_offset, 0);
        assert_eq!(selection.range.focus_offset, "猫".len());
        session
            .document_find_step(DocumentFindDirection::Next)
            .unwrap();
    }
    for needle in ["splitwords", "split words", "split\nwords", "invisible", ""] {
        assert_eq!(
            session
                .document_find(&DocumentFindQuery::new(needle))
                .unwrap()
                .count,
            0,
            "{needle}"
        );
        assert!(session.document().text_selection().is_none());
    }
}

#[test]
fn livery_find_ignores_soft_wraps_but_respects_forced_breaks() {
    let mut boxed = spawn_site(
        "https://example.test/",
        Some(
            "<p style='width:60px;font:16px monospace'>one <b>two</b> three</p><p>four<br>five</p>",
        ),
    );
    let session = livery(&mut boxed);
    session.frame(400, 300);
    let result = session
        .document_find(&DocumentFindQuery::new("one two three"))
        .unwrap();
    assert_eq!(result.count, 1);
    let selection = session.document().text_selection().unwrap();
    assert_eq!(selection.text, "one two three");
    assert!(selection.rects.len() > 1);
    let result = session
        .document_find(&DocumentFindQuery::new("fourfive"))
        .unwrap();
    assert_eq!(result.count, 0, "a hard break should not fuse two words");
}
