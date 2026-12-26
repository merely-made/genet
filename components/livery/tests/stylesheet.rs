use livery::{
    PropertyValue,
    cascade::{DeclaredValue, Origin, parse_declaration_block},
    media::Device,
    stylesheet::{ContainerSnapshot, CssRule, Stylesheet},
    values::{ContainerType, FontLengths, WritingMode},
};

#[test]
fn stylesheet_parser_recovers_rules_and_media_groups() {
    let sheet = Stylesheet::parse(
        r#"
        /* comment with a fake } */
        main, section { display: block; color: #202733; }
        @media screen and (min-width: 700px) {
            .wide { width: 42rem; }
        }
        @future (display: grid) { .future { display: block; } }
        :not() { color: red; }
        footer { display: block; }
        "#,
        Origin::Author,
    );

    assert_eq!(sheet.rules().len(), 3);
    assert_eq!(sheet.diagnostics().len(), 2);
    assert!(
        sheet
            .diagnostics()
            .iter()
            .any(|error| error.message == "unsupported at-rule")
    );
}

#[test]
fn stylesheet_and_cssom_keep_quoted_markers_inside_nested_values() {
    let mut sheet = Stylesheet::parse(
        r#"main {
            --nested: outer(inner("/* keep ; } */"), 1/**/px);
            content: "/* literal } ; */";
            /* actual comment with } and ; */
            color: red;
        }
        aside { color: blue; }
        /* unterminated comment"#,
        Origin::Author,
    );
    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
    assert_eq!(sheet.rules().len(), 2);
    let main = &sheet.rules()[0];
    assert_eq!(main.declaration_block().custom.len(), 1);
    assert!(main.declaration_block().errors.is_empty());
    assert!(matches!(
        &main.declaration_block().custom[0].value,
        livery::custom::CustomDeclaredValue::Value(value) if value.contains("1/**/px")
    ));
    assert!(main.declaration_text().contains("/* literal } ; */"));
    assert!(main.declaration_text().contains("/* keep ; } */"));
    assert!(!main.declaration_text().contains("actual comment"));
    let cssom = sheet.items()[0].cssom_rule();
    assert!(
        cssom
            .style_text
            .as_deref()
            .unwrap()
            .contains("/* literal } ; */")
    );

    sheet
        .insert_rule(
            r#"article { --quoted: "say \"/* keep */\""; /* remove */ color: green; }"#,
            1,
        )
        .expect("insert a rule with a quoted marker");
    assert_eq!(sheet.rules().len(), 3);
    let inserted = sheet.items()[1].cssom_rule();
    assert!(
        inserted
            .style_text
            .as_deref()
            .unwrap()
            .contains("/* keep */")
    );
    assert!(
        !inserted
            .style_text
            .as_deref()
            .unwrap()
            .contains("/* remove */")
    );
}

#[test]
fn border_radius_shorthand_expands_to_corner_longhands() {
    let block = parse_declaration_block("border-radius: 2px 4px 6px 8px");
    assert!(block.errors.is_empty(), "{:?}", block.errors);
    assert_eq!(block.declarations.len(), 4);
    let values = block
        .declarations
        .iter()
        .map(|declaration| declaration.value.clone())
        .collect::<Vec<_>>();
    assert!(matches!(
        values[0],
        DeclaredValue::Value(PropertyValue::Radius(_))
    ));
    assert!(matches!(
        values[3],
        DeclaredValue::Value(PropertyValue::Radius(_))
    ));
}

#[test]
fn statement_at_rules_do_not_take_later_rules_with_them() {
    let sheet = Stylesheet::parse(
        "@charset \"UTF-8\";\nbody { display: block }\n@layer base, theme;\nnav { display: block }\n\
         @view-transition base, theme;\nmain { display: block }",
        Origin::Author,
    );

    assert_eq!(sheet.rules().len(), 3);
    assert_eq!(sheet.items().len(), 4);
    assert_eq!(sheet.diagnostics().len(), 1);
    assert_eq!(sheet.diagnostics()[0].message, "unsupported at-rule");
    assert_eq!(sheet.diagnostics()[0].prelude, "@view-transition base, theme");
}

#[test]
fn html_comment_marks_are_ignored_between_top_level_rules_only() {
    let sheet = Stylesheet::parse(
        "<!-- <!-- a { color: red } --> b { color: red } <!--\n@media all { --> c { color: red } } -->",
        Origin::Author,
    );
    let selectors: Vec<_> = sheet
        .rules()
        .iter()
        .map(|rule| rule.selector_text().to_owned())
        .collect();
    assert_eq!(selectors, ["a", "b"]);
}

#[test]
fn malformed_tail_is_retained_as_a_diagnostic() {
    let sheet = Stylesheet::parse("main { display: block } trailing", Origin::Author);

    assert_eq!(sheet.rules().len(), 1);
    assert_eq!(sheet.diagnostics().len(), 1);
    assert_eq!(sheet.diagnostics()[0].message, "expected a rule block");
}

#[test]
fn stylesheet_parser_retains_opacity_keyframes() {
    let sheet = Stylesheet::parse(
        "@keyframes fade { from { opacity: 0; } 50% { opacity: 0.5; } to { opacity: 1; } }",
        Origin::Author,
    );

    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
    assert_eq!(sheet.keyframes().len(), 1);
    let keyframes = sheet.keyframes()[0].rule();
    assert_eq!(keyframes.name(), "fade");
    assert_eq!(
        keyframes
            .frames()
            .iter()
            .map(|frame| frame.offset())
            .collect::<Vec<_>>(),
        vec![0.0, 0.5, 1.0]
    );
    assert_eq!(keyframes.frames()[0].declarations().declarations.len(), 1);
}

#[test]
fn object_model_retains_top_level_rule_identity() {
    let sheet = Stylesheet::parse(
        r#"
        main { color: #202733; }
        @media (min-width: 700px) { .wide { width: 42rem; } .wider { width: 44rem; } }
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        footer { display: block; }
        "#,
        Origin::Author,
    );

    assert_eq!(sheet.items().len(), 4);
    assert!(matches!(sheet.items()[0], CssRule::Style(_)));
    let CssRule::Media(media) = &sheet.items()[1] else {
        panic!("expected a media rule");
    };
    assert_eq!(media.query().to_string(), "(min-width: 700px)");
    assert_eq!(media.children().len(), 2);
    assert!(matches!(sheet.items()[2], CssRule::Keyframes(_)));
    assert_eq!(sheet.rules().len(), 4);
    assert_eq!(sheet.keyframes().len(), 1);
}

#[test]
fn container_rules_retain_boolean_size_queries_and_names() {
    let sheet = Stylesheet::parse(
        "@container sidebar (width >= 300px) and (100px < height < 500px) { \
           .card { color: green; } \
         }",
        Origin::Author,
    );
    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
    let CssRule::Container(container) = &sheet.items()[0] else {
        panic!("expected container rule");
    };
    let [condition] = container.query().conditions() else {
        panic!("expected one condition");
    };
    assert_eq!(condition.name(), Some("sidebar"));
    assert_eq!(container.children().len(), 1);
    assert_eq!(sheet.rules().len(), 1);

    let snapshot = ContainerSnapshot {
        names: vec!["sidebar".to_owned()],
        container_type: ContainerType::Size,
        writing_mode: WritingMode::HorizontalTb,
        width: 320.0,
        height: 240.0,
        font: FontLengths::UNKNOWN,
        root_font: FontLengths::UNKNOWN,
    };
    assert!(container.query().matches(
        std::slice::from_ref(&snapshot),
        &Device::screen(800.0, 600.0)
    ));
    assert!(!container.query().matches(
        &[ContainerSnapshot {
            width: 280.0,
            ..snapshot
        }],
        &Device::screen(800.0, 600.0)
    ));
}

#[test]
fn a_container_condition_measures_with_the_queried_container() {
    let device = Device::screen(800.0, 600.0);
    let container = |container_type, writing_mode, width, height, size| ContainerSnapshot {
        names: Vec::new(),
        container_type,
        writing_mode,
        width,
        height,
        font: FontLengths::of_size(size),
        root_font: FontLengths::of_size(10.0),
    };
    let horizontal = WritingMode::HorizontalTb;
    let nearest_first = [
        container(ContainerType::Size, horizontal, 40.0, 30.0, 40.0),
        container(ContainerType::InlineSize, horizontal, 80.0, 90.0, 16.0),
        container(ContainerType::Size, horizontal, 100.0, 400.0, 16.0),
    ];
    for (condition, holds) in [
        ("(width = 1em)", true),
        ("(width = 4rem)", true),
        ("(width = 50cqw)", true),
        ("(width = 10cqh)", true),
        ("(width = 50cqi)", true),
        ("(width = 10cqb)", true),
        ("(width = 100cqw)", false),
        ("(width = 5vw)", true),
    ] {
        let sheet = Stylesheet::parse(
            &format!("@container {condition} {{ p {{ width: 1px }} }}"),
            Origin::Author,
        );
        let CssRule::Container(rule) = &sheet.items()[0] else {
            panic!("expected container rule");
        };
        assert_eq!(rule.query().matches(&nearest_first, &device), holds, "{condition}");
    }
    let vertical = [
        ContainerSnapshot {
            writing_mode: WritingMode::VerticalRl,
            ..nearest_first[0].clone()
        },
        nearest_first[1].clone(),
        nearest_first[2].clone(),
    ];
    for (condition, holds) in [
        ("(inline-size = 30px)", true),
        ("(block-size = 40px)", true),
        ("(width = 10cqi)", true),
        ("(width = 50cqb)", true),
    ] {
        let sheet = Stylesheet::parse(
            &format!("@container {condition} {{ p {{ width: 1px }} }}"),
            Origin::Author,
        );
        let CssRule::Container(rule) = &sheet.items()[0] else {
            panic!("expected container rule");
        };
        assert_eq!(rule.query().matches(&vertical, &device), holds, "{condition}");
    }
}

#[test]
fn insert_rule_reindexes_the_cascade_view() {
    let mut sheet = Stylesheet::parse("main { color: #111111; }", Origin::Author);
    let generation = sheet.generation();

    let index = sheet
        .insert_rule("main { color: #222222; }", 1)
        .expect("insert at end");
    assert_eq!(index, 1);
    assert!(sheet.generation() > generation);
    assert_eq!(sheet.rules().len(), 2);

    sheet
        .insert_rule("main { color: #333333; }", 0)
        .expect("insert at front");
    let orders: Vec<u64> = (0..sheet.rules().len() as u64).collect();
    let actual: Vec<u64> = sheet
        .rules()
        .iter()
        .map(|rule| rule.source_order())
        .collect();
    assert_eq!(actual, orders);
}

#[test]
fn delete_rule_removes_a_media_group_whole() {
    let mut sheet = Stylesheet::parse(
        "main { color: #111111; } @media (min-width: 1px) { .a { width: 1px; } .b { width: 2px; } }",
        Origin::Author,
    );
    assert_eq!(sheet.rules().len(), 3);
    sheet.delete_rule(1).expect("delete the media group");
    assert_eq!(sheet.items().len(), 1);
    assert_eq!(sheet.rules().len(), 1);
}

#[test]
fn rule_mutation_rejects_bad_input_without_a_generation_bump() {
    use livery::stylesheet::RuleMutationError;

    let mut sheet = Stylesheet::parse("main { color: #111111; }", Origin::Author);
    let generation = sheet.generation();
    assert_eq!(
        sheet.insert_rule("main { color: #222222; }", 5),
        Err(RuleMutationError::IndexSize)
    );
    assert!(matches!(
        sheet.insert_rule("a { color: red; } b { color: blue; }", 0),
        Err(RuleMutationError::Syntax(_))
    ));
    assert!(matches!(
        sheet.insert_rule(":not( { color: red; }", 0),
        Err(RuleMutationError::Syntax(_))
    ));
    assert_eq!(sheet.delete_rule(9), Err(RuleMutationError::IndexSize));
    assert_eq!(sheet.generation(), generation);
    assert_eq!(sheet.rules().len(), 1);
}
