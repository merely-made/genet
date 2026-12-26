//! `@namespace` rules: where they may stand, how they read, and when they may change.

use livery::cascade::Origin;
use livery::stylesheet::{CssRule, CssomRuleKind, RuleEdit, RuleMutationError, Stylesheet};

fn sheet(source: &str) -> Stylesheet {
    Stylesheet::parse(source, Origin::Author)
}

fn kinds(sheet: &Stylesheet) -> Vec<CssomRuleKind> {
    (sheet.items().iter())
        .map(|rule| rule.cssom_rule().kind())
        .collect()
}

#[test]
fn a_namespace_reads_as_it_was_meant() {
    let sheet = sheet(
        "@charset \"utf-8\"; @namespace svg url(http://a.test); @NameSpace 'b'; @namespace url(\"c\");",
    );
    let read: Vec<_> = (sheet.items().iter())
        .map(|rule| match rule {
            CssRule::Namespace(names) => (names.prefix(), names.url(), rule.cssom_rule().css_text()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                Some("svg"),
                "http://a.test",
                "@namespace svg url(\"http://a.test\");".to_owned()
            ),
            (None, "b", "@namespace url(\"b\");".to_owned()),
            (None, "c", "@namespace url(\"c\");".to_owned()),
        ]
    );
}

#[test]
fn a_namespace_counts_only_before_other_rules() {
    use CssomRuleKind::{Namespace, Style};
    let late = sheet("@namespace a 'a'; a|b { color: red } @namespace c 'c'; c|d { color: red }");
    assert_eq!(kinds(&late), [Namespace, Style]);
    let after_mistake = sheet("a|b { color: red } @namespace a 'a'; a|b { color: red }");
    assert_eq!(kinds(&after_mistake), [Namespace, Style]);
    let nested =
        sheet("@namespace a 'a'; @media all { a|b { c|d & { color: red } & a|e { color: red } } }");
    assert_eq!(kinds(&nested), [Namespace, CssomRuleKind::Media]);
    assert_eq!(nested.items()[1].children()[0].children().len(), 1);
}

#[test]
fn malformed_namespaces_are_dropped() {
    for source in [
        "@namespace;",
        "@namespace a;",
        "@namespace a b 'c';",
        "@namespace 'a' 'b';",
        "@namespace a 'b' {}",
        "@namespaces a 'b';",
        "@media all { @namespace a 'b'; }",
    ] {
        let sheet = sheet(source);
        let count = (sheet.items().iter())
            .filter(|rule| matches!(rule, CssRule::Namespace(_)))
            .count();
        assert_eq!(count, 0, "{source}");
    }
}

#[test]
fn namespaces_change_only_while_nothing_uses_them() {
    let mut open = sheet("@namespace a 'a';");
    assert_eq!(
        open.insert_rule("b { color: red }", 0),
        Err(RuleMutationError::Hierarchy)
    );
    assert_eq!(open.insert_rule("@namespace c 'c';", 0), Ok(0));
    assert_eq!(open.insert_rule("c|b { color: red }", 2), Ok(2));
    assert_eq!(
        open.insert_rule("@namespace d 'd';", 0),
        Err(RuleMutationError::InvalidState)
    );
    assert_eq!(open.delete_rule(0), Err(RuleMutationError::InvalidState));
    assert_eq!(open.delete_rule(2), Ok(()));
    assert_eq!(open.delete_rule(0), Ok(()));
    assert!(matches!(
        open.insert_rule("c|b { color: red }", 1),
        Err(RuleMutationError::Syntax(_))
    ));
}

#[test]
fn a_new_selector_knows_the_namespaces_of_its_sheet() {
    let mut sheet = sheet("@namespace a 'a'; b { color: red; & i { color: blue } }");
    assert!(sheet.edit_rule(&[1], RuleEdit::Selector("a|b")));
    assert!(!sheet.edit_rule(&[1], RuleEdit::Selector("x|b")));
    assert_eq!(
        sheet.items()[1].cssom_rule().selector_text(),
        Some("a|b")
    );
}
