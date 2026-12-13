// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use accesskit::Role;
use accesskit_consumer::Tree;

use super::*;

fn projection(name: Option<&str>, value: Option<&str>) -> TreeUpdate {
    let root = DocumentA11yNodeId::new(1);
    let child = DocumentA11yNodeId::new(2);
    let document = DocumentA11yNode {
        id: root,
        parent: None,
        children: vec![child],
        role: DocumentA11yRole::Document,
        name: Some("Node view".into()),
        description: None,
        value: None,
        numeric_value: None,
        numeric_minimum: None,
        numeric_maximum: None,
        table: Default::default(),
        bounds: None,
        state: Default::default(),
        actions: vec![],
    };
    let run = DocumentA11yNode {
        id: child,
        parent: Some(root),
        children: vec![],
        role: DocumentA11yRole::StaticText,
        name: name.map(str::to_owned),
        value: value.map(str::to_owned),
        ..document.clone()
    };
    let support = DocumentA11ySupport::new(A11yCapability::Partial, ["Static text only"]).unwrap();
    accesskit_tree_from_projection(DocumentA11yProjection::new(
        1,
        support,
        root,
        vec![document, run],
    ))
}

#[test]
fn smolweb_name_only_run_is_readable_as_a_document_range() {
    let text = " · e\u{301}🦀\r\n";
    let update = projection(Some(text), None);
    assert_eq!(update.nodes[0].1.value(), None);
    let run = &update.nodes[1].1;
    assert_eq!(run.role(), Role::TextRun);
    assert_eq!(run.label(), Some(text));
    assert_eq!(run.character_lengths(), &[1, 2, 1, 3, 4, 2]);
    let tree = Tree::new(update, true);
    assert_eq!(tree.state().root().document_range().text(), text);
}

#[test]
fn explicit_and_empty_values_survive_range_reads() {
    for (name, value, expected) in [
        (Some("label"), Some("content"), "content"),
        (Some("label"), Some(""), ""),
        (None, None, ""),
    ] {
        let update = projection(name, value);
        assert_eq!(update.nodes[1].1.value(), Some(expected));
        assert_eq!(
            Tree::new(update, true)
                .state()
                .root()
                .document_range()
                .text(),
            expected
        );
    }
}

#[test]
fn long_combining_sequence_cannot_truncate_a_byte_length() {
    let text = format!("a{}", "\u{301}".repeat(160));
    let update = projection(Some(&text), None);
    let mut end = 0;
    for &length in update.nodes[1].1.character_lengths() {
        end += usize::from(length);
        assert!(text.is_char_boundary(end));
    }
    assert_eq!(end, text.len());
}
