use cadency::{PseudoClass, SelectorList, StateReach};

#[derive(Clone, Debug, PartialEq)]
enum State {
    Hover,
    Focus,
}

impl PseudoClass for State {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "hover" => Some(Self::Hover),
            "focus" => Some(Self::Focus),
            _ => None,
        }
    }
}

fn asked(list: &SelectorList<State>) -> Vec<StateReach> {
    let hover = |state: &State| *state == State::Hover;
    let mut reaches: Vec<_> = list
        .state_dependencies(hover)
        .iter()
        .map(cadency::StateDependency::reach)
        .collect();
    reaches.sort();
    reaches
}

#[test]
fn a_selector_says_whose_match_a_state_decides() {
    use StateReach::{Descendants, Element, Siblings};
    for (source, reaches) in [
        ("a", &[][..]),
        ("a:focus", &[]),
        ("a:hover", &[Element]),
        ("a:hover::before", &[Element]),
        (".menu a:hover:focus", &[Element]),
        (".menu:hover a", &[Descendants]),
        (".menu:hover > li > a:hover", &[Element, Descendants]),
        ("a:hover + b", &[Siblings]),
        ("a:hover ~ b c", &[Siblings]),
        ("a:hover c ~ b", &[Descendants]),
        (":is(a, b:hover)", &[Element]),
        (":is(a:hover b) c", &[Descendants]),
        (":not(:hover) b", &[Descendants]),
        ("b:nth-child(1 of :hover)", &[Siblings]),
        ("a:has(b:hover)", &[]),
        (":host(:hover) a", &[Descendants]),
        ("slot:hover::slotted(a)", &[Descendants]),
        ("::slotted(a:hover)", &[Element]),
        ("x-card:hover::part(knob)", &[Descendants]),
        ("x-card::part(knob):hover", &[Element]),
    ] {
        let list = SelectorList::<State>::parse(source).unwrap();
        assert_eq!(asked(&list), reaches, "{source}");
    }
}

#[test]
fn nested_rules_ask_what_their_parents_ask() {
    let mut parent = SelectorList::<State>::parse(".menu:hover").unwrap();
    for _ in 0..12 {
        (parent, _) = SelectorList::parse_nested("& a, & > b", &parent).unwrap();
    }
    let reaches = asked(&parent);
    assert!(reaches.contains(&StateReach::Descendants), "{reaches:?}");
    assert!(reaches.len() < 100, "{}", reaches.len());
}
