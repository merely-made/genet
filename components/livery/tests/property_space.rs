use livery::{
    PropertyId, ShorthandId, UNIMPLEMENTED_LONGHANDS, UNIMPLEMENTED_SHORTHANDS,
    cascade::{DeclarationErrorKind, parse_declaration_block},
    unimplemented_longhand, unimplemented_shorthand,
};

#[test]
fn unimplemented_space_is_disjoint_and_resolvable() {
    assert!(!UNIMPLEMENTED_LONGHANDS.is_empty());
    assert!(!UNIMPLEMENTED_SHORTHANDS.is_empty());
    for entry in UNIMPLEMENTED_LONGHANDS {
        assert_eq!(
            PropertyId::from_css_name(entry.name),
            None,
            "{} is implemented and still listed as unimplemented",
            entry.name
        );
        assert_eq!(
            ShorthandId::from_css_name(entry.name),
            None,
            "{}",
            entry.name
        );
        assert_eq!(
            unimplemented_longhand(entry.name).map(|found| found.name),
            Some(entry.name)
        );
        assert_eq!(entry.name, entry.name.to_ascii_lowercase());
        assert!(
            !entry.group.is_empty() && !entry.spec_url.is_empty(),
            "{}",
            entry.name
        );
    }
    for entry in UNIMPLEMENTED_SHORTHANDS {
        assert_eq!(
            PropertyId::from_css_name(entry.name),
            None,
            "{}",
            entry.name
        );
        assert_eq!(
            ShorthandId::from_css_name(entry.name),
            None,
            "{}",
            entry.name
        );
        assert_eq!(
            unimplemented_shorthand(entry.name).map(|found| found.name),
            Some(entry.name)
        );
        assert!(!entry.sub_properties.is_empty(), "{}", entry.name);
    }
}

#[test]
fn inherited_flag_follows_the_fork_struct_table() {
    for entry in UNIMPLEMENTED_LONGHANDS {
        let group_inherited = matches!(
            entry.group,
            "font"
                | "inherited_box"
                | "inherited_svg"
                | "inherited_table"
                | "inherited_text"
                | "inherited_ui"
                | "list"
        );
        assert_eq!(
            entry.inherited, group_inherited,
            "{} disagrees with its group {}",
            entry.name, entry.group
        );
    }
}

#[test]
fn parser_rejects_known_unimplemented_distinguishably() {
    let cursor = unimplemented_longhand("cursor").expect("cursor is not implemented yet");
    assert_eq!(cursor.group, "inherited_ui");

    let block = parse_declaration_block(
        "cursor: pointer; caret-color: red; not-a-property: 1; color: red;",
    );
    let kinds: Vec<(&str, DeclarationErrorKind)> = block
        .errors
        .iter()
        .map(|error| (error.name.as_str(), error.kind))
        .collect();
    assert!(kinds.contains(&("cursor", DeclarationErrorKind::KnownUnimplemented)));
    assert!(kinds.contains(&("caret-color", DeclarationErrorKind::KnownUnimplemented)));
    assert!(kinds.contains(&("not-a-property", DeclarationErrorKind::UnknownProperty)));
    assert!(!kinds.iter().any(|(name, _)| *name == "color"));
}

#[test]
fn aliases_resolve_to_their_canonical_entry() {
    assert_eq!(
        PropertyId::from_css_name("word-wrap"),
        Some(PropertyId::OverflowWrap)
    );
    assert_eq!(PropertyId::OverflowWrap.metadata().name, "overflow-wrap");
    assert!(unimplemented_longhand("overflow-wrap").is_none());
    assert!(unimplemented_longhand("word-wrap").is_none());
}

#[test]
fn display_serializes_the_outside_inside_and_list_item_roles() {
    use livery::values::Display;

    for (input, css) in [
        ("flex inline", "inline-flex"),
        ("inline flex", "inline-flex"),
        ("block flow-root", "flow-root"),
        ("table inline", "inline-table"),
        ("list-item flow-root inline", "inline flow-root list-item"),
        ("block list-item flow", "list-item"),
        ("grid run-in", "run-in grid"),
        ("table-row-group", "table-row-group"),
    ] {
        assert_eq!(input.parse::<Display>().unwrap().to_string(), css);
    }
    for input in [
        "inline inline",
        "flow grid",
        "flex list-item",
        "inline-flex block",
        "table-cell list-item",
        "none inline",
    ] {
        assert!(input.parse::<Display>().is_err(), "{input}");
    }
}

#[test]
fn generated_interpolation_dispatches_by_family() {
    use livery::values::{Color, ComputedColor, Display, Interpolate, Opacity};
    use livery::{ComputedValues, PropertyValue};

    let from = PropertyValue::Color(ComputedColor::from("#000000".parse::<Color>().unwrap()));
    let to = PropertyValue::Color(ComputedColor::from("#0000ff".parse::<Color>().unwrap()));
    let mid = from.interpolate(&to, 0.5);
    assert_eq!(
        mid,
        PropertyValue::Color(ComputedColor::from(Color::interpolate(
            &"#000000".parse().unwrap(),
            &"#0000ff".parse().unwrap(),
            0.5
        )))
    );

    let from = PropertyValue::Display(Display::BLOCK);
    let to = PropertyValue::Display(Display::FLEX);
    assert_eq!(
        from.interpolate(&to, 0.49),
        PropertyValue::Display(Display::BLOCK)
    );
    assert_eq!(
        from.interpolate(&to, 0.5),
        PropertyValue::Display(Display::FLEX)
    );

    let mut style = ComputedValues::default();
    let value = PropertyValue::Opacity("0.25".parse::<Opacity>().unwrap());
    style.set(PropertyId::Opacity, value.clone()).unwrap();
    assert_eq!(style.get(PropertyId::Opacity), value);
}

fn example_of(seed: &'static str) -> &'static str {
    match seed {
        "hex" => "#123456",
        "px" => "12px",
        "em" => "2em",
        "rem" => "3rem",
        "percentage" => "25%",
        "number" => "0.5",
        "integer" => "3",
        "translate()" => "translate(5px)",
        seed => seed,
    }
}

#[test]
fn the_animation_class_of_a_property_is_what_its_values_do() {
    use livery::{AnimationClass, PropertyValue};

    for &property in PropertyId::ALL {
        let metadata = property.metadata();
        let values = metadata
            .seed_values
            .iter()
            .chain([&metadata.initial])
            .filter_map(|css| PropertyValue::parse(property, example_of(css)).ok())
            .collect::<Vec<_>>();
        let joined = values
            .iter()
            .any(|from| values.iter().any(|to| from.interpolates_with(to)));
        match metadata.animation {
            AnimationClass::ByComputedValue => {
                assert!(joined, "{} never interpolates", metadata.name);
            },
            AnimationClass::Discrete => {
                assert!(!joined, "{} interpolates", metadata.name);
            },
            AnimationClass::None => {},
        }
    }
}
