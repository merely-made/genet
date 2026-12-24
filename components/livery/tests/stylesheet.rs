use livery::{
    PropertyValue,
    cascade::{DeclaredValue, Origin, parse_declaration_block},
    media::Device,
    stylesheet::{ContainerSnapshot, CssRule, Stylesheet},
    values::{ContainerType, FontStyle, WritingMode},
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
        @supports (display: grid) { .future { display: block; } }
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
fn stylesheet_retains_bounded_font_face_descriptors() {
    let sheet = Stylesheet::parse(
        "@font-face { font-family: test-face; src: local(ignored), url('/fonts/test.ttf') \
         format('truetype'); font-feature-settings: 'liga' off; } \
         .sample { font-family: test-face; font-feature-settings: 'liga' on; }",
        Origin::Author,
    );

    assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
    assert_eq!(sheet.font_faces().len(), 1);
    let face = &sheet.font_faces()[0];
    assert_eq!(face.family(), "test-face");
    assert_eq!(face.sources(), [Box::<str>::from("/fonts/test.ttf")]);
    assert_eq!(face.feature_settings().to_string(), "\"liga\" off");
    assert_eq!(face.traits(), Default::default());
    assert_eq!(sheet.rules().len(), 1);
    assert!(matches!(sheet.items()[0], CssRule::FontFace(_)));
}

#[test]
fn font_face_descriptors_declare_weight_style_and_width() {
    let face = |descriptors: &str| {
        let source = format!("@font-face {{ font-family: f; src: url(f.ttf); {descriptors} }}");
        let sheet = Stylesheet::parse(&source, Origin::Author);
        assert!(sheet.diagnostics().is_empty(), "{:?}", sheet.diagnostics());
        sheet.font_faces()[0].clone()
    };
    for (descriptors, weight, style, width) in [
        ("", None, None, None),
        (
            "font-weight: bold; font-style: italic",
            Some(700),
            Some(FontStyle::Italic),
            None,
        ),
        (
            "font-weight: 350; font-weight: heavy",
            Some(350),
            None,
            None,
        ),
        (
            "font-weight: 100 900; font-stretch: 62.5%",
            None,
            None,
            Some(625),
        ),
        (
            "font-width: condensed; font-style: oblique 10deg 20deg",
            None,
            Some(FontStyle::Oblique),
            Some(750),
        ),
        (
            "font-style: italic 10deg; font-weight: bolder",
            None,
            None,
            None,
        ),
        (
            "font-weight: bold; font-weight: auto; font-display: swap; made-up: 1",
            None,
            None,
            None,
        ),
    ] {
        let traits = face(descriptors).traits();
        assert_eq!(
            (traits.weight, traits.style, traits.width_permille),
            (weight, style, width),
            "{descriptors}"
        );
    }
}

#[test]
fn font_face_sources_skip_formats_that_cannot_be_read() {
    let sheet = Stylesheet::parse(
        "@font-face { font-family: f; src: url(a.eot) format('embedded-opentype'), \
         url('b,(.woff') format(WOFF), local(c), url(d.svg#d) format(\"svg\"), \
         URL( data:font/ttf;base64,AA== ), url(e.ttf) }",
        Origin::Author,
    );
    let sources: Vec<_> = sheet.font_faces()[0]
        .sources()
        .iter()
        .map(|url| &**url)
        .collect();
    assert_eq!(sources, ["b,(.woff", "data:font/ttf;base64,AA==", "e.ttf"]);
}

#[test]
fn font_face_descriptors_that_do_not_parse_leave_the_earlier_ones() {
    let sheet = Stylesheet::parse(
        "@font-face { font-family: f; src: url(good.ttf); src: nonsense; src: url(late.ttf) !important; \
         font-family: g ! IMPORTANT; font-weight: 700; font-weight: 300 !important }",
        Origin::Author,
    );
    let face = &sheet.font_faces()[0];
    assert_eq!(face.family(), "f");
    assert_eq!(face.sources(), [Box::<str>::from("good.ttf")]);
    assert_eq!(face.traits().weight, Some(700));
}

#[test]
fn font_face_rules_read_back_what_they_declare() {
    let source = r#"@font-face { font-family: "a\"b 1"; src: url("x\"y\\z.ttf") }"#;
    let sheet = Stylesheet::parse(source, Origin::Author);
    let rule = sheet.items()[0].cssom_rule();
    let again = Stylesheet::parse(&rule.css_text, Origin::Author);
    let (first, second) = (&sheet.font_faces()[0], &again.font_faces()[0]);
    assert_eq!(first.family(), "a\"b 1");
    assert_eq!(first.family(), second.family());
    assert_eq!(first.sources(), second.sources());
}

#[test]
fn font_face_rules_keep_their_descriptors_in_the_object_model() {
    let sheet = Stylesheet::parse(
        "@font-face { font-family: f; src: url(f.ttf); font-weight: 700; unicode-range: U+41; \
         font-weight: 300; nonsense: 1 }",
        Origin::Author,
    );
    let rule = sheet.items()[0].cssom_rule();
    assert_eq!(
        rule.style_text.as_deref(),
        Some("font-family: f; src: url(\"f.ttf\"); unicode-range: U+41; font-weight: 300;")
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
        "@charset \"UTF-8\";\nbody { display: block }\n@layer base, theme;\nmain { display: block }",
        Origin::Author,
    );

    assert_eq!(sheet.rules().len(), 2);
    assert_eq!(sheet.diagnostics().len(), 1);
    assert_eq!(sheet.diagnostics()[0].message, "unsupported at-rule");
    assert_eq!(sheet.diagnostics()[0].prelude, "@layer base, theme");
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
    let keyframes = &sheet.keyframes()[0];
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
    assert_eq!(media.condition(), "(min-width: 700px)");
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
    assert_eq!(container.query().name(), Some("sidebar"));
    assert_eq!(container.children().len(), 1);
    assert_eq!(sheet.rules().len(), 1);

    let snapshot = ContainerSnapshot {
        names: vec!["sidebar".to_owned()],
        container_type: ContainerType::Size,
        writing_mode: WritingMode::HorizontalTb,
        width: 320.0,
        height: 240.0,
        inline_size: 320.0,
        block_size: 240.0,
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
