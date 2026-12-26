use cadency::{ParseErrorKind, PseudoClass, SelectorList};

#[derive(Clone, Debug, PartialEq)]
enum State {
    Hover,
    Level(i32),
}

impl PseudoClass for State {
    fn parse(name: &str) -> Option<Self> {
        (name == "hover").then_some(Self::Hover)
    }

    fn parse_functional(name: &str, arguments: &mut cssparser::Parser<'_>) -> Option<Self> {
        let level = arguments.expect_integer().ok()?;
        (name == "level").then_some(Self::Level(level))
    }
}

type List = SelectorList<State>;

#[test]
fn pseudo_elements_without_a_box_are_known_by_name() {
    for source in [
        "::marker",
        "::selection",
        "p::placeholder",
        "::backdrop",
        "::file-selector-button:hover",
        "::-webkit-scrollbar-thumb",
        "::-WebKit-Anything:hover",
        "::before::marker",
        "::highlight(found)",
        "::picker(select)",
        ":first-line",
        "::slotted(p)::before",
        "::part(knob)::after",
        "::part(knob):hover::before",
    ] {
        assert!(List::parse(source).is_ok(), "{source}");
    }
}

#[test]
fn a_misplaced_or_unknown_pseudo_element_makes_the_selector_invalid() {
    for source in [
        "::unknown",
        ":marker",
        ":selection",
        "::marker > p",
        "::marker::before",
        "::marker.on",
        "::selection:hover",
        "::before::before",
        "::slotted(p):hover",
        "::slotted(p)::slotted(b)",
        ":not(::selection)",
        "::highlight()",
        "::highlight(a b)",
        "::picker(1)",
    ] {
        assert!(List::parse(source).is_err(), "{source}");
    }
}

#[test]
fn a_functional_pseudo_class_is_read_by_whoever_knows_it() {
    assert!(List::parse("h1:level( 2 )").is_ok());
    for source in ["h1:level()", "h1:level(x)", "h1:level(2 3)"] {
        assert!(List::parse(source).is_err(), "{source}");
    }
    let error = List::parse("h1:other(2)").unwrap_err();
    assert!(matches!(error.kind, ParseErrorKind::UnsupportedPseudo(_)));
}
