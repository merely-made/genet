use genet_document_resources::{
    ResolvedImportRule, ResolvedStylesheet, StylesheetImportParent, StylesheetOwner,
};
use genet_livery::{RuleEdit, RuleMutationError, StyleSet};

fn sheet(sheet_id: u64, node: u64, text: &str) -> ResolvedStylesheet {
    ResolvedStylesheet {
        sheet_id,
        owner: StylesheetOwner::Inline,
        owner_node: Some(node),
        owner_version: 0,
        source_url: None,
        requested_url: None,
        content_type: None,
        media: None,
        imports: Vec::new(),
        import_parent: None,
        text: text.to_owned(),
        document_order: sheet_id,
    }
}

fn importing(mut sheet: ResolvedStylesheet, url: &str, child: u64) -> ResolvedStylesheet {
    sheet.imports.push(ResolvedImportRule {
        authored_url: url.to_owned(),
        resolved_url: url.to_owned(),
        child_sheet_id: Some(child),
    });
    sheet
}

fn imported(sheet_id: u64, parent: u64, text: &str) -> ResolvedStylesheet {
    ResolvedStylesheet {
        owner: StylesheetOwner::Imported,
        owner_node: None,
        import_parent: Some(StylesheetImportParent {
            sheet_id: parent,
            import_index: 0,
        }),
        ..sheet(sheet_id, 0, text)
    }
}

fn keys(styles: &StyleSet) -> Vec<u64> {
    styles
        .author_sheets()
        .iter()
        .map(|sheet| sheet.key())
        .collect()
}

fn rule(styles: &StyleSet, sheet: u64, path: &[usize]) -> Option<String> {
    styles.cssom_rule(sheet, path).map(|rule| rule.css_text())
}

#[test]
fn a_sheet_keeps_its_key_until_it_is_read_anew() {
    let mut styles = StyleSet::parse_resolved("", &[sheet(0, 7, "a {}"), sheet(1, 8, "b {}")]);
    let [first, second] = keys(&styles)[..] else {
        panic!("two sheets");
    };
    styles.insert_cssom_rule(second, &[], "c {}", 1).unwrap();
    styles.replace_author_sheets(&[
        sheet(0, 9, "new {}"),
        sheet(1, 7, "a {}"),
        sheet(2, 8, "b {}"),
    ]);
    let now = keys(&styles);
    assert_eq!(now[1..], [first, second]);
    assert!(!now[1..].contains(&now[0]));
    assert_eq!(rule(&styles, second, &[1]).as_deref(), Some("c { }"));

    styles.replace_author_sheets(&[sheet(0, 7, "other {}"), sheet(1, 8, "b {}")]);
    let later = keys(&styles);
    assert_eq!(later[1], second);
    assert!(!now.contains(&later[0]));
    assert!(styles.sheet(first).is_none() && styles.sheet(now[0]).is_none());
}

#[test]
fn a_held_sheet_stays_usable_without_its_element() {
    let mut styles = StyleSet::parse_resolved("", &[sheet(0, 7, "a { top: 1px }")]);
    let old = keys(&styles)[0];
    styles.hold_sheet(old);
    styles.replace_author_sheets(&[sheet(0, 7, "b { top: 2px }")]);
    let generation = styles.generation();
    assert_eq!(styles.rules().len(), 1);
    assert_eq!(styles.sheet(old).unwrap().owner_node(), None);

    styles.insert_cssom_rule(old, &[], "c {}", 1).unwrap();
    assert!(styles.edit_cssom_rule(old, &[0], RuleEdit::Selector("d")));
    styles.set_cssom_sheet_media(old, "print");
    styles.set_cssom_sheet_disabled(old, true);
    assert_eq!(rule(&styles, old, &[0]).as_deref(), Some("d { top: 1px; }"));
    assert_eq!(rule(&styles, old, &[1]).as_deref(), Some("c { }"));
    assert_eq!(styles.cssom_sheet_media(old).as_deref(), Some("print"));
    assert!(styles.sheet(old).unwrap().is_disabled());
    assert_eq!((styles.generation(), styles.rules().len()), (generation, 1));

    styles.release_sheet(old);
    assert!(styles.sheet(old).is_none());
    assert_eq!(
        styles.insert_cssom_rule(old, &[], "c {}", 0),
        Err(RuleMutationError::IndexSize)
    );
}

#[test]
fn a_held_sheet_keeps_what_it_imports() {
    let text = "@import 'one.css'; a {}";
    let mut styles = StyleSet::parse_resolved(
        "",
        &[
            imported(0, 1, "b {}"),
            importing(sheet(1, 7, text), "one.css", 0),
        ],
    );
    let [child, parent] = keys(&styles)[..] else {
        panic!("two sheets");
    };
    assert_eq!(styles.cssom_imported_sheet(parent, 0), Some(child));
    assert_eq!(styles.cssom_imported_sheet(parent, 1), None);
    styles.hold_sheet(parent);
    styles.replace_author_sheets(&[]);
    assert_eq!(styles.cssom_imported_sheet(parent, 0), Some(child));
    assert_eq!(rule(&styles, child, &[0]).as_deref(), Some("b { }"));
    styles.set_cssom_sheet_media(child, "print");
    assert_eq!(
        rule(&styles, parent, &[0]).as_deref(),
        Some("@import url(\"one.css\") print;")
    );

    styles.hold_sheet(child);
    styles.release_sheet(parent);
    assert!(styles.sheet(parent).is_none() && styles.sheet(child).is_some());
    styles.release_sheet(child);
    assert!(styles.sheet(child).is_none());

    styles.replace_author_sheets(&[
        imported(0, 1, "b {}"),
        importing(sheet(1, 7, text), "one.css", 0),
    ]);
    let [child, parent] = keys(&styles)[..] else {
        panic!("two sheets");
    };
    styles.hold_sheet(parent);
    styles.replace_author_sheets(&[]);
    styles.release_sheet(parent);
    assert!(styles.sheet(child).is_none());
}

#[test]
fn a_removed_rule_can_be_held() {
    let mut styles =
        StyleSet::parse_resolved("", &[sheet(0, 7, "@media all { a { & b {} } c {} }")]);
    let key = keys(&styles)[0];
    let removed = styles.take_cssom_rule(key, &[0, 0], 0).unwrap();
    assert_eq!(rule(&styles, key, &[0, 0]).as_deref(), Some("a { }"));
    assert_eq!(
        rule(&styles, removed, &[0, 0, 0]).as_deref(),
        Some("& b { }")
    );
    let generation = styles.generation();
    assert!(styles.edit_cssom_rule(removed, &[0, 0, 0], RuleEdit::Selector(".c")));
    assert_eq!(
        rule(&styles, removed, &[0, 0, 0]).as_deref(),
        Some("& .c { }")
    );
    assert_eq!(styles.generation(), generation);
    let another = styles.take_cssom_rule(key, &[], 0).unwrap();
    assert_ne!(another, removed);
    assert_eq!(styles.rules().len(), 0);
    styles.release_sheet(removed);
    assert!(styles.sheet(removed).is_none() && styles.sheet(another).is_some());
}
