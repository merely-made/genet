//! Which names a selector may give a prefix, and what a prefix without a namespace does.

use cadency::{Namespaces, ParseErrorKind, PseudoClass, SelectorList};

#[derive(Clone, Debug, PartialEq)]
struct Hover;

impl PseudoClass for Hover {
    fn parse(name: &str) -> Option<Self> {
        (name == "hover").then_some(Self)
    }
}

type List = SelectorList<Hover>;

fn drawings() -> Namespaces {
    let mut namespaces = Namespaces::default();
    namespaces.declare(Some("svg"), "http://www.w3.org/2000/svg");
    namespaces
}

#[test]
fn a_prefix_has_to_be_declared() {
    for source in [
        "svg|a",
        "svg|*",
        "p svg|a:hover",
        "[svg|href]",
        ":not(svg|a)",
        "[svg|x=y i]",
    ] {
        assert!(List::parse_in(source, &drawings()).is_ok(), "{source}");
        let refused = List::parse(source).unwrap_err().kind;
        assert_eq!(
            refused,
            ParseErrorKind::NamespacePrefix("svg".into()),
            "{source}"
        );
    }
    assert!(List::parse_in("SVG|a", &drawings()).is_err());
    for source in ["*|a", "|a", "*|*", "[*|href]", "[|href]"] {
        assert!(List::parse(source).is_ok(), "{source}");
    }
    for source in ["svg|", "svg| a", "svg|.a", "[svg|]", "svg|svg|a"] {
        assert!(List::parse_in(source, &drawings()).is_err(), "{source}");
    }
}

#[test]
fn a_forgiving_list_drops_what_has_no_namespace() {
    let list = List::parse(":is(unknown|a, b)").unwrap();
    assert_eq!(list.selectors().len(), 1);
}

#[test]
fn a_namespace_adds_no_weight() {
    let weight = |source: &str| {
        let list = List::parse_in(source, &drawings()).unwrap();
        list.selectors()[0].specificity()
    };
    assert_eq!(weight("svg|a.b"), weight("a.b"));
    assert_eq!(weight("svg|*"), weight("*"));
}
