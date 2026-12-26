use livery::{
    cascade::{CascadeLayer, Origin},
    media::Device,
    stylesheet::{CssomRuleKind, RuleMutationError, Stylesheet},
};

fn sheet(source: &str) -> Stylesheet {
    Stylesheet::parse(source, Origin::Author)
}

fn places(source: &str) -> Vec<(String, CascadeLayer)> {
    let sheet = sheet(source);
    assert!(
        sheet.diagnostics().is_empty(),
        "{source}: {:?}",
        sheet.diagnostics()
    );
    sheet
        .rules()
        .iter()
        .map(|rule| (rule.selector_text().to_owned(), rule.layer()))
        .collect()
}

fn named(rules: &[(&str, Option<u32>)]) -> Vec<(String, CascadeLayer)> {
    rules
        .iter()
        .map(|(name, layer)| {
            let layer = layer.map_or(CascadeLayer::Unlayered, CascadeLayer::Layer);
            ((*name).to_owned(), layer)
        })
        .collect()
}

#[test]
fn layers_keep_the_order_of_their_first_names() {
    for (source, expected) in [
        (
            "p {} @layer a { a {} } @layer b { b {} } @layer a { c {} }",
            &[("p", None), ("a", Some(0)), ("b", Some(1)), ("c", Some(0))][..],
        ),
        (
            "@layer b, a; @layer a { a {} } @layer b { b {} }",
            &[("a", Some(1)), ("b", Some(0))],
        ),
        (
            "@layer a { @layer x { a {} } b {} } @layer a.x { c {} } @layer { d {} } @layer { e {} }",
            &[
                ("a", Some(0)),
                ("b", Some(1)),
                ("c", Some(0)),
                ("d", Some(2)),
                ("e", Some(3)),
            ],
        ),
        (
            "@media print { @layer b { b {} } } @supports (color: red) { @layer a { a {} } }",
            &[("b", Some(0)), ("a", Some(1))],
        ),
        (
            "@supports (color: 1) { @layer b { b {} } } @layer a { a {} }",
            &[("a", Some(0))],
        ),
        (
            "i { @layer a { & b {} color: red } } @layer A { u {} }",
            &[("i", None), ("& b", Some(0)), ("", Some(0)), ("u", Some(1))],
        ),
    ] {
        assert_eq!(places(source), named(expected), "{source}");
    }
}

#[test]
fn a_layer_knows_its_place_and_its_conditions() {
    let sheet = sheet(
        "@layer a; @media (min-width: 900px) { @layer b.c { @layer d; } } \
         @container (width > 1px) { @layer e {} }",
    );
    let wide = Device::screen(1000.0, 600.0);
    let narrow = Device::screen(500.0, 600.0);
    let layers: Vec<_> = sheet
        .layers()
        .iter()
        .map(|layer| {
            (
                layer.item(),
                layer.outer(),
                layer.name().expect("a name").to_string(),
                layer.conditions().hold_for_names(&wide),
                layer.conditions().hold_for_names(&narrow),
            )
        })
        .collect();
    assert_eq!(
        layers,
        [
            (0, None, "a".to_owned(), true, true),
            (1, None, "b.c".to_owned(), true, false),
            (1, Some(1), "d".to_owned(), true, false),
            (2, None, "e".to_owned(), true, true),
        ]
    );
}

#[test]
fn names_in_groups_know_the_conditions_around_them() {
    let sheet = sheet(
        "@media (min-width: 900px) { @keyframes k { to { color: red } } \
           @supports (color: red) { @layer a { \
             @font-face { font-family: f; src: url(f.woff) } \
             @counter-style c { symbols: a } } } } \
         @supports (color: 1) { @keyframes never { to { color: red } } }",
    );
    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
    let narrow = Device::screen(500.0, 600.0);
    assert_eq!(sheet.keyframes().len(), 1);
    assert!(!sheet.keyframes()[0].applies(&narrow));
    assert_eq!(sheet.keyframes()[0].layer(), None);
    assert_eq!(sheet.font_faces().len(), 1);
    assert!(!sheet.font_faces()[0].applies(&narrow));
    assert_eq!(sheet.font_faces()[0].layer(), Some(0));
    assert_eq!(sheet.counter_styles().len(), 1);
    assert_eq!(sheet.counter_styles()[0].layer(), Some(0));
}

#[test]
fn scripts_see_layers_and_conditions_as_rules() {
    let sheet = sheet(
        "@layer a, b.c; @layer { p { color: red } } @LAYER A.B-c\\31 {} \
         @SUPPORTS(color:red){ @layer x; }",
    );
    let rules: Vec<_> = sheet
        .items()
        .iter()
        .map(|rule| {
            let rule = rule.cssom_rule();
            let name = rule.name().unwrap_or_else(|| rule.layer_names().join(" + "));
            (rule.kind(), name, rule.css_text())
        })
        .collect();
    let expected = [
        (CssomRuleKind::LayerStatement, "a + b.c", "@layer a, b.c;"),
        (
            CssomRuleKind::LayerBlock,
            "",
            "@layer {\n  p { color: red; }\n}",
        ),
        (CssomRuleKind::LayerBlock, "A.B-c1", "@layer A.B-c1 {\n}"),
        (
            CssomRuleKind::Supports,
            "",
            "@supports (color:red) {\n  @layer x;\n}",
        ),
    ];
    for (rule, (kind, name, text)) in rules.iter().zip(expected) {
        assert_eq!(
            (rule.0, rule.1.as_str(), rule.2.as_str()),
            (kind, name, text)
        );
    }
}

#[test]
fn malformed_layers_and_conditions_are_dropped() {
    for source in [
        "@layer a b;",
        "@layer a. b;",
        "@layer;",
        "@layer a, b {}",
        "@layer initial;",
        "@supports {}",
        "@supports foo {}",
        "@supports (color: red);",
    ] {
        let sheet = sheet(&format!("{source} p {{ color: red }}"));
        assert_eq!(sheet.items().len(), 1, "{source}");
        assert_eq!(sheet.diagnostics().len(), 1, "{source}");
    }
}

#[test]
fn insertions_keep_the_rules_of_groups() {
    let source = "@media all {} @supports (color: red) {} @layer a {} p { @media all {} }";
    let insert = |path: &[usize], rule: &str| match sheet(source).insert_rule_in(path, rule, 0) {
        Ok(_) => "ok",
        Err(RuleMutationError::Hierarchy) => "hierarchy",
        Err(RuleMutationError::Syntax(_)) => "syntax",
        Err(RuleMutationError::IndexSize) => "index",
        Err(RuleMutationError::InvalidState) => "state",
    };
    let (ok, syntax, hierarchy) = ("ok", "syntax", "hierarchy");
    for (rule, in_groups, in_style) in [
        ("@layer a;", ok, syntax),
        ("@layer a {}", ok, ok),
        ("@layer {}", ok, ok),
        ("@layer a, b {}", syntax, syntax),
        ("@layer;", syntax, syntax),
        ("@supports (a) {}", ok, ok),
        ("@supports a {}", syntax, syntax),
        ("@font-face { font-family: f; src: url(f) }", ok, hierarchy),
        ("@keyframes k { to { color: red } }", ok, hierarchy),
        ("@counter-style c { symbols: a }", ok, hierarchy),
        ("@import 'a';", hierarchy, hierarchy),
        ("@namespace 'a';", hierarchy, hierarchy),
        ("@charset 'a';", syntax, syntax),
        ("p {}", ok, ok),
    ] {
        for group in 0..3 {
            assert_eq!(insert(&[group], rule), in_groups, "{rule}");
        }
        for path in [&[3][..], &[3, 0]] {
            assert_eq!(insert(path, rule), in_style, "{rule} {path:?}");
        }
    }
}

#[test]
fn layer_names_may_stand_before_namespaces_but_not_between_them() {
    for (source, expected) in [
        (
            "@layer a; @namespace s 'u'; @layer b; @namespace x 'v'; s|p {}",
            "@layer a; | @namespace s url(\"u\"); | @layer b; | s|p { }",
        ),
        ("@layer a {} @namespace s 'u'; s|p {}", "@layer a {\n}"),
        (
            "p { @layer x; @layer y { color: red } }",
            "p {\n  @layer y {\n  color: red;\n}\n}",
        ),
    ] {
        let rules: Vec<_> = sheet(source)
            .items()
            .iter()
            .map(|rule| rule.cssom_rule().css_text())
            .collect();
        assert_eq!(rules.join(" | "), expected, "{source}");
    }
    let mut layered = sheet("@layer a;");
    for index in 0..2 {
        assert_eq!(
            layered.insert_rule("@namespace s 'u'", index),
            Err(RuleMutationError::InvalidState)
        );
    }
    assert_eq!(layered.insert_rule("@layer z", 0), Ok(0));
    assert_eq!(layered.insert_rule("@layer q {}", 0), Ok(0));
    assert_eq!(layered.insert_rule("@layer end;", 3), Ok(3));
    assert_eq!(layered.items().len(), 4);

    let source = "@layer q; @namespace s 'u'; @namespace t 'v'; s|p {}";
    for (rule, admitted) in [
        ("@layer z;", [true, true, false, true]),
        ("@layer z {}", [false, false, false, true]),
        ("p {}", [false, false, false, true]),
        ("@media all {}", [false, false, false, true]),
    ] {
        for (index, is_admitted) in admitted.into_iter().enumerate() {
            let mut layered = sheet(source);
            let expected = is_admitted
                .then_some(index)
                .ok_or(RuleMutationError::Hierarchy);
            assert_eq!(
                layered.insert_rule(rule, index),
                expected,
                "{rule} at {index}"
            );
            assert_eq!(layered.items().len(), 4 + usize::from(is_admitted));
        }
    }
}
