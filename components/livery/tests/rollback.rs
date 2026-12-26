use livery::cascade::{
    CascadeLayer, DECLARATIONS_IN_RULE, MatchedCustomDeclaration, MatchedDeclaration, Origin,
    Specificity, cascade_with_custom, parse_declaration_block,
};
use livery::custom::CustomProperties;
use livery::{ComputedValues, PropertyId};

use CascadeLayer::{Attached, Layer, Unlayered};
use Origin::{Author, AuthorPresentationalHint, User, UserAgent};

type Rule<'a> = (&'a str, Origin, CascadeLayer);

fn computed(
    parent: Option<&ComputedValues>,
    parent_custom: Option<&CustomProperties>,
    rules: &[Rule<'_>],
) -> (ComputedValues, CustomProperties) {
    let mut declarations = Vec::new();
    let mut custom = Vec::new();
    for (rule, (css, origin, layer)) in rules.iter().enumerate() {
        let block = parse_declaration_block(css);
        assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
        let first = rule as u64 * DECLARATIONS_IN_RULE;
        let specificity = Specificity(1);
        declarations.extend(block.declarations.into_iter().zip(first..).map(
            |(declaration, source_order)| MatchedDeclaration {
                declaration,
                origin: *origin,
                tree: 0,
                layer: *layer,
                specificity,
                source_order,
                source_url: None,
                occurrence: None,
            },
        ));
        custom.extend(
            block
                .custom
                .into_iter()
                .zip(first..)
                .map(|(declaration, source_order)| MatchedCustomDeclaration {
                    declaration,
                    origin: *origin,
                    tree: 0,
                    layer: *layer,
                    specificity,
                    source_order,
                }),
        );
    }
    cascade_with_custom(parent, parent_custom, declarations, custom)
}

fn z_index(rules: &[Rule<'_>]) -> String {
    computed(None, None, rules)
        .0
        .get(PropertyId::ZIndex)
        .to_css_string()
}

#[test]
fn revert_goes_back_to_the_origin_below() {
    for (rules, expected) in [
        (&[("z-index: 1", UserAgent, Unlayered)][..], "1"),
        (
            &[
                ("z-index: 1", UserAgent, Unlayered),
                ("z-index: 2", User, Unlayered),
                ("z-index: 3", Author, Layer(0)),
                ("z-index: 4", Author, Unlayered),
                ("z-index: revert", Author, Unlayered),
            ],
            "2",
        ),
        (
            &[
                ("z-index: 1", UserAgent, Unlayered),
                ("z-index: 2", User, Unlayered),
                ("z-index: revert", User, Unlayered),
                ("z-index: revert", Author, Unlayered),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", UserAgent, Unlayered),
                ("z-index: 2", AuthorPresentationalHint, Unlayered),
                ("z-index: revert", Author, Unlayered),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", UserAgent, Unlayered),
                ("z-index: revert !important", Author, Unlayered),
                ("z-index: 2", Author, Unlayered),
                ("z-index: 3", Author, Attached),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1 !important", UserAgent, Unlayered),
                ("z-index: revert !important", UserAgent, Unlayered),
                ("z-index: 2", Author, Unlayered),
            ],
            "auto",
        ),
    ] {
        assert_eq!(z_index(rules), expected, "{rules:?}");
    }
}

#[test]
fn revert_layer_goes_back_to_the_layer_below() {
    for (rules, expected) in [
        (
            &[
                ("z-index: 1", Author, Layer(0)),
                ("z-index: 2", Author, Layer(1)),
                ("z-index: revert-layer", Author, Layer(1)),
            ][..],
            "1",
        ),
        (
            &[
                ("z-index: 1", Author, Layer(0)),
                ("z-index: revert-layer", Author, Layer(1)),
                ("z-index: 2", Author, Unlayered),
                ("z-index: revert-layer", Author, Unlayered),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", Author, Unlayered),
                ("z-index: 2; z-index: revert-layer", Author, Attached),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", Author, Layer(0)),
                ("z-index: 2", Author, Unlayered),
                ("z-index: revert-layer !important", Author, Layer(1)),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", Author, Layer(1)),
                ("z-index: 2", Author, Layer(0)),
                ("z-index: revert-layer !important", Author, Layer(0)),
            ],
            "auto",
        ),
        (
            &[
                ("z-index: 1", AuthorPresentationalHint, Unlayered),
                ("z-index: revert-layer", Author, Unlayered),
            ],
            "1",
        ),
    ] {
        assert_eq!(z_index(rules), expected, "{rules:?}");
    }
}

#[test]
fn revert_rule_goes_back_to_the_rule_before() {
    for (rules, expected) in [
        (
            &[
                ("z-index: 1", Author, Unlayered),
                ("z-index: 2; z-index: revert-rule", Author, Unlayered),
            ][..],
            "1",
        ),
        (
            &[
                ("z-index: 1", UserAgent, Unlayered),
                ("z-index: revert-rule", Author, Layer(0)),
                ("z-index: revert-rule", Author, Unlayered),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", Author, Unlayered),
                (
                    "z-index: revert-rule !important; z-index: 2",
                    Author,
                    Unlayered,
                ),
            ],
            "1",
        ),
        (
            &[
                ("z-index: 1", Author, Unlayered),
                ("z-index: revert-rule", Author, Attached),
            ],
            "1",
        ),
    ] {
        assert_eq!(z_index(rules), expected, "{rules:?}");
    }
}

#[test]
fn a_side_goes_back_to_its_logical_form_and_the_other_way_round() {
    for (rules, expected) in [
        (
            [
                ("margin-inline-start: 1px", Author, Layer(0)),
                ("margin-left: revert-layer", Author, Unlayered),
            ],
            "1px",
        ),
        (
            [
                ("margin-left: 1px", Author, Layer(0)),
                ("margin-inline: revert-layer", Author, Unlayered),
            ],
            "1px",
        ),
        (
            [
                (
                    "margin-inline-end: 1px; direction: rtl",
                    UserAgent,
                    Unlayered,
                ),
                ("margin: 2px; margin-left: revert", Author, Unlayered),
            ],
            "1px",
        ),
        (
            [
                ("margin-left: 1px; direction: rtl", UserAgent, Unlayered),
                (
                    "direction: ltr; direction: revert; margin-inline-start: revert",
                    Author,
                    Unlayered,
                ),
            ],
            "1px",
        ),
    ] {
        let (values, _) = computed(None, None, &rules);
        let margin = values.get(PropertyId::MarginLeft).to_css_string();
        assert_eq!(margin, expected, "{rules:?}");
    }
}

#[test]
fn a_variable_can_hold_the_keyword() {
    let rules = [
        ("--back: revert-layer; z-index: 1", Author, Layer(0)),
        ("z-index: 2", Author, Unlayered),
        ("z-index: var(--none, revert-layer)", Author, Unlayered),
    ];
    assert_eq!(z_index(&rules), "1");
    let rules = [
        ("margin-left: 1px", UserAgent, Unlayered),
        ("margin: var(--none, revert)", Author, Unlayered),
    ];
    let (values, _) = computed(None, None, &rules);
    assert_eq!(values.get(PropertyId::MarginLeft).to_css_string(), "1px");
}

#[test]
fn custom_properties_go_back_too() {
    let (parent, parent_custom) =
        computed(None, None, &[("--a: outer; --b: outer", Author, Unlayered)]);
    let of = |rules: &[Rule<'_>], name: &str| {
        computed(Some(&parent), Some(&parent_custom), rules)
            .1
            .get(name)
            .cloned()
    };
    let rules = [
        ("--a: low; --b: revert-layer", Author, Layer(0)),
        ("--a: high", Author, Unlayered),
        ("--a: revert-layer; --c: var(--a)", Author, Unlayered),
    ];
    assert_eq!(of(&rules, "--a").as_deref(), Some("low"));
    assert_eq!(of(&rules, "--b").as_deref(), Some("outer"));
    assert_eq!(of(&rules, "--c").as_deref(), Some("low"));
    let rules = [
        ("--a: 1", Author, Unlayered),
        ("--a: 2; --a: revert-rule", Author, Unlayered),
        ("--b: revert", Author, Unlayered),
    ];
    assert_eq!(of(&rules, "--a").as_deref(), Some("1"));
    assert_eq!(of(&rules, "--b").as_deref(), Some("outer"));
}

#[test]
fn all_reaches_every_property_but_the_direction() {
    let (parent, _) = computed(
        None,
        None,
        &[(
            "color: rgb(1, 2, 3); direction: rtl; z-index: 5",
            Author,
            Unlayered,
        )],
    );
    let of = |css: &str| {
        let rules = [
            (
                "color: rgb(4, 5, 6); z-index: 1; direction: ltr",
                UserAgent,
                Unlayered,
            ),
            ("color: rgb(7, 8, 9); z-index: 2", Author, Unlayered),
            (css, Author, Unlayered),
        ];
        let (values, custom) = computed(Some(&parent), None, &rules);
        [
            values.get(PropertyId::Color).to_css_string(),
            values.get(PropertyId::ZIndex).to_css_string(),
            values.get(PropertyId::Direction).to_css_string(),
            custom.get("--x").cloned().unwrap_or("none".to_owned()),
        ]
        .join(" | ")
    };
    for (css, expected) in [
        ("--x: 1; all: initial", "rgb(0, 0, 0) | auto | ltr | 1"),
        ("--x: 1; all: inherit", "rgb(1, 2, 3) | 5 | ltr | 1"),
        ("all: unset", "rgb(1, 2, 3) | auto | ltr | none"),
        ("all: revert", "rgb(4, 5, 6) | 1 | ltr | none"),
        ("all: revert-rule", "rgb(7, 8, 9) | 2 | ltr | none"),
        ("all: unset; z-index: 3", "rgb(1, 2, 3) | 3 | ltr | none"),
        ("z-index: 3; all: unset", "rgb(1, 2, 3) | auto | ltr | none"),
        (
            "z-index: 3 !important; all: unset",
            "rgb(1, 2, 3) | 3 | ltr | none",
        ),
        (
            "--x: revert; all: var(--none, revert)",
            "rgb(4, 5, 6) | 1 | ltr | none",
        ),
        ("all: var(--none)", "rgb(1, 2, 3) | auto | ltr | none"),
    ] {
        assert_eq!(of(css), expected, "{css}");
    }
    let block = parse_declaration_block("all: red");
    assert_eq!(block.errors.len(), 1);
    assert!(block.declarations.is_empty());
}

#[test]
fn the_style_attribute_wins_over_every_layer() {
    for (rules, expected) in [
        (
            [
                ("z-index: 1 !important", Author, Layer(0)),
                ("z-index: 2 !important", Author, Attached),
            ],
            "2",
        ),
        (
            [
                ("z-index: 1", Author, Attached),
                ("z-index: 2", Author, Unlayered),
            ],
            "1",
        ),
        (
            [
                ("z-index: 1 !important", Author, Layer(0)),
                ("z-index: 2 !important", Author, Layer(1)),
            ],
            "1",
        ),
    ] {
        assert_eq!(z_index(&rules), expected, "{rules:?}");
    }
}
