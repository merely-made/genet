use livery::cascade::Origin;
use livery::stylesheet::{CssRule, CssomRuleKind, RuleMutationError, Stylesheet};
use livery::{SupportsCondition, supports_condition, supports_declaration};

fn condition(source: &str) -> Option<SupportsCondition> {
    source.parse().ok()
}

fn holds(source: &str) -> Option<bool> {
    condition(source).map(|condition| condition.holds())
}

#[test]
fn declarations_hold_when_their_value_is_read() {
    for (source, expected) in [
        ("(margin: 0)", true),
        ("(margin:0)", true),
        ("( margin : 0 )", true),
        ("(padding: inherit)", true),
        ("(display: inline-block !important)", true),
        (r#"(background: url("a.png"))"#, true),
        ("(color: var(--a) anything)", true),
        ("(--foo: whatever)", true),
        ("(--foo: whatever !important)", true),
        ("(--foo: whatever !bogus)", false),
        ("(color: red !bogus)", false),
        ("(color: rainbow)", false),
        ("(unknown: 0)", false),
        ("(margin: 0;)", false),
        ("(margin: )", false),
        ("(margin)", false),
        ("(margin: 0 or padding: 0)", false),
        ("()", false),
    ] {
        assert_eq!(holds(source), Some(expected), "{source}");
    }
}

#[test]
fn conditions_join_with_words_between_white_space() {
    for (source, expected) in [
        ("not (foo: bar)", true),
        ("NOT (foo: bar)", true),
        ("(margin: 0) and (display: inline)", true),
        ("(margin: 0) and (foo: bar) and (color: red)", false),
        ("(foo: bar) or (color: red) or (foo: baz)", true),
        ("((margin: 0) and (foo: bar)) or (color: red)", true),
        ("(not (foo: bar))", true),
        ("( ( margin: 0 ) )", true),
        ("not(foo: bar)", false),
        ("(foo(bar))", false),
        ("not unknown(!@#% { ... } more() @stuff [ ])", true),
        ("((margin: 0) and (display: inline) or (color: red))", false),
        ("((color: red) or(color: blue))", false),
    ] {
        assert_eq!(holds(source), Some(expected), "{source}");
    }
    for source in [
        "",
        "margin: 0",
        "[margin: 0]",
        "(margin: 0",
        "(margin: 0) )",
        "(margin: 0])",
        "(margin: 0) and",
        "and (margin: 0)",
        "(margin: 0) (color: red)",
        "(margin: 0) or(color: red)",
        "not not (margin: 0)",
        "(margin: 0) and (color: red) or (foo: bar)",
        "(margin: 0) or (color: red) and (foo: bar)",
        "not (margin: 0) and (color: red)",
    ] {
        let expected = (source == "(margin: 0").then_some(true);
        assert_eq!(holds(source), expected, "{source}");
    }
}

#[test]
fn selectors_hold_when_every_part_is_known() {
    for (selector, expected) in [
        ("div", true),
        ("a > b + .c ~ #d", true),
        ("a::before", true),
        (":is(a, b)", true),
        (":has(> a)", true),
        ("&", true),
        ("", false),
        ("a, b", false),
        ("> a", false),
        ("a | b", false),
        ("::-webkit-unknown", false),
        (":is(:unknown, a)", false),
        (":where(:unknown)", false),
        (":not(:is(:unknown))", false),
        (":has(:is(:unknown, a))", false),
        (":nth-child(2n 4)", false),
    ] {
        let source = format!("selector({selector})");
        assert_eq!(holds(&source), Some(expected), "{source}");
    }
}

#[test]
fn fonts_and_at_rules_are_named_by_one_word() {
    for (source, expected) in [
        ("font-format(woff2)", true),
        ("font-format(OpenType)", true),
        ("font-format('woff2')", false),
        ("font-format(woff, woff2)", false),
        ("font-format(unknown)", false),
        ("font-tech(color-COLRv1)", true),
        ("font-tech(features-opentype)", true),
        ("font-tech(feature-opentype)", false),
        ("at-rule(@supports)", true),
        ("at-rule(@layer)", true),
        ("at-rule( @MEDIA )", true),
        ("at-rule(@support\\73)", true),
        ("at-rule(@charset)", false),
        ("at-rule(@unknown)", false),
        ("at-rule(media)", false),
        ("at-rule(@counter-style; system: fixed)", false),
    ] {
        assert_eq!(holds(source), Some(expected), "{source}");
    }
}

#[test]
fn a_condition_keeps_its_text() {
    for (source, expected) in [
        ("(color : red) or ( color:blue )", None),
        ("({x})", None),
        ("(func(x))", None),
        ("  (color: /* a comment */ red) ", Some("(color:  red)")),
        ("at-rule( @supports )", Some("at-rule(@supports)")),
        ("at-rule(@a\\ b)", None),
        ("at-rule(@\\31 23)", None),
        ("at-rule(@--\\31 23)", Some("at-rule(@--123)")),
        (
            "((at-rule(@x )) and (a: b)) or (at-rule( @y): c)",
            Some("((at-rule(@x)) and (a: b)) or (at-rule( @y): c)"),
        ),
    ] {
        let condition = condition(source).unwrap_or_else(|| panic!("{source}"));
        assert_eq!(condition.css_text(), expected.unwrap_or(source));
    }
}

#[test]
fn scripts_ask_with_a_condition_or_a_declaration() {
    assert!(supports_condition("color: red"));
    assert!(supports_condition("(color: red) and (margin: 0)"));
    assert!(supports_condition("selector(a)"));
    assert!(!supports_condition("color: rainbow"));
    assert!(!supports_condition("not"));

    assert!(supports_declaration("margin", "10px 20px"));
    assert!(supports_declaration("COLOR", "  red "));
    assert!(supports_declaration("--a b", "anything"));
    assert!(!supports_declaration(" color ", "red"));
    assert!(!supports_declaration("color", "red !important"));
    assert!(!supports_declaration("color", "red; margin: 0"));
    assert!(!supports_declaration("--a", "x)"));
    assert!(!supports_declaration("unicode-range", "inherit"));
}

#[test]
fn only_rules_under_a_condition_that_holds_apply() {
    let sheet = Stylesheet::parse(
        "@supports (margin: 0) { a { color: red } @media print { b { color: red } } }
         @supports (foo: bar) { c { color: red } @font-face { font-family: x; src: url(x) } }
         @supports margin: 0 { d { color: red } }
         e { @supports (margin: 0) { color: red; & f { color: red } } }",
        Origin::Author,
    );
    let selectors: Vec<_> = sheet.rules().iter().map(|rule| rule.selector_text()).collect();
    assert_eq!(selectors, ["a", "b", "e", "", "& f"]);
    assert!(sheet.font_faces().is_empty());
    assert_eq!(sheet.items().len(), 3);
    assert_eq!(sheet.diagnostics().len(), 1);
    let CssRule::Supports(rule) = &sheet.items()[1] else {
        panic!("a supports rule");
    };
    assert!(!rule.condition().holds());
    assert_eq!(rule.children().len(), 2);
}

#[test]
fn a_supports_rule_is_a_group_for_scripts() {
    let mut sheet = Stylesheet::parse("@supports (foo:bar) {} a {}", Origin::Author);
    assert_eq!(sheet.insert_rule_in(&[0], "a { color: red }", 0), Ok(0));
    assert_eq!(
        sheet.insert_rule_in(&[0], "@import url(a.css);", 0),
        Err(RuleMutationError::Hierarchy)
    );
    assert!(sheet.insert_rule("@supports foo {}", 0).is_err());
    let rule = sheet.items()[0].cssom_rule();
    assert_eq!(rule.kind(), CssomRuleKind::Supports);
    assert_eq!(rule.condition_text().as_deref(), Some("(foo:bar)"));
    assert_eq!(
        rule.css_text(),
        "@supports (foo:bar) {\n  a { color: red; }\n}"
    );
    assert_eq!(sheet.rules().len(), 1);
}
