use livery::cascade::{DeclaredValue, parse_declaration_block};
use livery::{ComputedValues, canonicalize_specified_value, computed_shorthand};

fn specified(value: &str) -> Option<String> {
    canonicalize_specified_value("white-space", value)
}

fn computed(value: &str) -> String {
    let mut style = ComputedValues::default();
    let block = parse_declaration_block(&format!("white-space: {value}"));
    assert!(block.errors.is_empty(), "{value}: {:?}", block.errors);
    for declaration in block.declarations {
        let DeclaredValue::Value(value) = declaration.value else {
            panic!("{value} is not a value");
        };
        style.set(declaration.property, value).unwrap();
    }
    computed_shorthand("white-space", &style).unwrap()
}

#[test]
fn white_space_reads_both_of_its_parts_in_any_order() {
    for (value, wanted) in [
        ("normal", "normal"),
        ("pre", "pre"),
        ("nowrap", "nowrap"),
        ("pre-wrap", "pre-wrap"),
        ("pre-line", "pre-line"),
        ("break-spaces", "break-spaces"),
        ("collapse", "normal"),
        ("wrap", "normal"),
        ("collapse wrap", "normal"),
        ("wrap collapse", "normal"),
        ("preserve nowrap", "pre"),
        ("nowrap preserve", "pre"),
        ("collapse nowrap", "nowrap"),
        ("nowrap collapse", "nowrap"),
        ("preserve", "pre-wrap"),
        ("preserve wrap", "pre-wrap"),
        ("wrap preserve", "pre-wrap"),
        ("break-spaces wrap", "break-spaces"),
        ("wrap break-spaces", "break-spaces"),
        ("preserve-breaks", "pre-line"),
        ("wrap preserve-breaks", "pre-line"),
        ("preserve-breaks nowrap", "preserve-breaks nowrap"),
        ("nowrap preserve-breaks", "preserve-breaks nowrap"),
        ("Break-Spaces", "break-spaces"),
    ] {
        assert_eq!(specified(value).as_deref(), Some(wanted), "{value}");
        assert_eq!(computed(value), wanted, "{value}");
    }
}

#[test]
fn white_space_refuses_what_its_grammar_does_not_have() {
    for value in [
        "",
        "auto",
        "normal pre",
        "nowrap pre-wrap",
        "pre-line break-spaces",
        "normal wrap",
        "collapse normal",
        "wrap nowrap",
        "collapse preserve",
        "balance",
        "collapse balance",
        "preserve balance",
        "pre, wrap",
    ] {
        assert!(
            !parse_declaration_block(&format!("white-space: {value}"))
                .errors
                .is_empty(),
            "{value}"
        );
    }
}
