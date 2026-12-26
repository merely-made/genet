use livery::{
    InlineShorthandExpansion, PropertyId, canonicalize_specified_value,
    classify_specified_shorthand, specified_shorthands,
};

fn text(name: &str, value: &str) -> Option<String> {
    canonicalize_specified_value(name, value)
}

fn longhands(name: &str, value: &str) -> Vec<(&'static str, String)> {
    let InlineShorthandExpansion::Expanded(parts) = classify_specified_shorthand(name, value)
    else {
        panic!("{name}: {value}");
    };
    parts
        .into_iter()
        .map(|part| (part.name, part.value))
        .collect()
}

#[test]
fn sides_are_written_in_their_shortest_form() {
    for (name, value, expected) in [
        ("margin", "1px 1px 1px 1px", "1px"),
        ("margin", "1px auto 1px auto", "1px auto"),
        ("padding", "1px 2px 3px 2px", "1px 2px 3px"),
        ("inset", "1px 2px 3px 4px", "1px 2px 3px 4px"),
        ("border-width", "thin thin", "thin"),
        (
            "border-style",
            "solid dashed solid dotted",
            "solid dashed solid dotted",
        ),
        ("border-color", "RED red", "red"),
        ("border-radius", "1px 2px 1px", "1px 2px"),
        ("border-radius", "1px / 1px", "1px"),
        (
            "border-radius",
            "5em / 1px 2% 3px 4%",
            "5em / 1px 2% 3px 4%",
        ),
        (
            "border-radius",
            "1px 1px 1px 1px / 1px 1px 2% 1px",
            "1px / 1px 1px 2%",
        ),
        ("border-top-left-radius", "1px 1px", "1px"),
        ("border-top-left-radius", "50% 60px", "50% 60px"),
        ("overflow", "hidden hidden", "hidden"),
        ("margin-inline", "1px 1px", "1px"),
        ("padding-block", "1px 2px", "1px 2px"),
        ("inset-inline", "auto", "auto"),
        ("border-block-width", "1px thick", "1px thick"),
        ("margin", "inherit", "inherit"),
    ] {
        assert_eq!(
            text(name, value).as_deref(),
            Some(expected),
            "{name}: {value}"
        );
    }
    for (name, value) in [
        ("margin", ""),
        ("margin", "1px 2px 3px 4px 5px"),
        ("margin-inline", "1px 2px 3px"),
        ("padding", "-1px"),
        ("margin", "1px inherit"),
        ("border-style", "wavy"),
        ("border-radius", "1em /"),
        ("border-radius", "/ 1em"),
        ("border-radius", "1px / 2px / 3px"),
        ("border-radius", "1px -2px"),
        ("border-radius", "1px 2px 3px 4px 5px"),
        ("border-top-left-radius", "1px 2px 3px"),
        ("border-top-left-radius", "1px / 2px"),
    ] {
        assert_eq!(text(name, value), None, "{name}: {value}");
    }
}

#[test]
fn a_line_leaves_out_what_it_starts_with() {
    for name in [
        "border",
        "border-top",
        "border-inline",
        "border-block-end",
        "column-rule",
    ] {
        for (value, expected) in [
            ("green double thin", "thin double green"),
            ("solid", "solid"),
            ("medium solid", "solid"),
            ("medium none currentcolor", "none"),
            ("1px red", "1px red"),
            ("unset", "unset"),
        ] {
            assert_eq!(
                text(name, value).as_deref(),
                Some(expected),
                "{name}: {value}"
            );
        }
        for value in [
            "",
            "1px 2px",
            "solid dashed",
            "1px solid red blue",
            "solid 5%",
        ] {
            assert_eq!(text(name, value), None, "{name}: {value}");
        }
    }
}

#[test]
fn a_container_leaves_out_the_plain_kind() {
    for (value, expected) in [
        ("none", "none"),
        ("none / normal", "none"),
        ("inline-size", "inline-size"),
        ("  FOO bar  /size", "FOO bar / size"),
        ("none/inline-size", "none / inline-size"),
        ("inherit", "inherit"),
    ] {
        assert_eq!(
            text("container", value).as_deref(),
            Some(expected),
            "{value}"
        );
    }
    for value in [
        "",
        "/ size",
        "none none",
        "none / inline-size normal",
        "none, none",
        "none / none",
        "a / size / size",
    ] {
        assert_eq!(text("container", value), None, "{value}");
    }
    assert_eq!(
        longhands("container", "sidebar"),
        [
            ("container-name", "sidebar".to_owned()),
            ("container-type", "normal".to_owned()),
        ]
    );
}

#[test]
fn a_line_sets_every_part_of_every_side() {
    assert_eq!(
        longhands("border-inline", "solid Red"),
        [
            ("border-inline-start-width", "medium".to_owned()),
            ("border-inline-end-width", "medium".to_owned()),
            ("border-inline-start-style", "solid".to_owned()),
            ("border-inline-end-style", "solid".to_owned()),
            ("border-inline-start-color", "red".to_owned()),
            ("border-inline-end-color", "red".to_owned()),
        ]
    );
}

#[test]
fn a_prefixed_name_stands_for_the_plain_one() {
    for (alias, name) in livery::PROPERTY_ALIASES {
        let known = PropertyId::from_css_name(alias).is_some()
            || livery::ShorthandId::from_css_name(alias).is_some()
            || livery::unimplemented_longhand(alias).is_some()
            || livery::unimplemented_shorthand(alias).is_some();
        assert!(known, "{alias}");
        assert_ne!(alias, name);
    }
    assert_eq!(
        text("-webkit-box-sizing", "border-box").as_deref(),
        Some("border-box")
    );
    assert_eq!(text("-webkit-flex", "1 2 3px").as_deref(), Some("1 2 3px"));
    assert_eq!(
        longhands("-webkit-border-radius", "1px 2px"),
        longhands("border-radius", "1px 2px")
    );
}

#[test]
fn a_shorthand_with_more_longhands_is_tried_first() {
    let shorthands = specified_shorthands();
    let place = |name: &str| {
        let place = shorthands
            .iter()
            .position(|(shorthand, _)| *shorthand == name);
        place.unwrap_or_else(|| panic!("{name} has no text"))
    };
    assert!(shorthands.is_sorted_by_key(|(_, longhands)| std::cmp::Reverse(longhands.len())));
    for order in [
        ["border", "border-color", "border-top"],
        ["border-inline", "border-inline-end", "border-inline-color"],
        ["margin", "margin-block", "margin-inline"],
    ] {
        assert!(order.map(place).is_sorted(), "{order:?}");
    }
    for (shorthand, longhands) in &shorthands {
        for longhand in longhands {
            assert!(
                PropertyId::from_css_name(longhand).is_some(),
                "{shorthand}: {longhand}"
            );
        }
    }
}
