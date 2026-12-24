use std::cell::Cell;

use livery::media::ViewportSizes;
use livery::values::{
    FontLength, FontLengths, LengthPercentage, MissingLengths, RelativeLengthEnvironment,
};

const UNITS: [(&str, &str, FontLength); 6] = [
    ("em", "rem", FontLength::Size),
    ("lh", "rlh", FontLength::LineHeight),
    ("ch", "rch", FontLength::ZeroAdvance),
    ("cap", "rcap", FontLength::CapHeight),
    ("ex", "rex", FontLength::XHeight),
    ("ic", "ric", FontLength::IdeographAdvance),
];

fn parse(input: &str) -> LengthPercentage {
    input.parse().expect(input)
}

fn environment() -> RelativeLengthEnvironment<'static> {
    RelativeLengthEnvironment::viewport(ViewportSizes::uniform(800.0, 600.0))
}

#[test]
fn every_unit_round_trips_alone_and_in_calc() {
    for (own, root, _) in UNITS {
        for unit in [own, root] {
            let alone = format!("2{unit}");
            assert_eq!(parse(&alone).to_string(), alone);
            assert_eq!(parse(&alone.to_uppercase()).to_string(), alone);
            let sum = format!("calc(10% + 2{unit} + 1vw)");
            assert_eq!(parse(&sum).to_string(), sum);
        }
    }
    assert_eq!(parse("calc(1px + 2ex)").to_string(), "calc(2ex + 1px)");
}

#[test]
fn a_length_waits_for_the_font_fact_it_needs() {
    for (own, root, length) in UNITS {
        for (unit, owner_is_root) in [(own, false), (root, true)] {
            let missing = Cell::new(MissingLengths::default());
            let value = parse(&format!("calc(2{unit} + 1px)"));
            let waiting = value.resolve_relative(environment().noting(&missing));
            assert_eq!(waiting, value);
            let named = missing.get();
            let expected = if owner_is_root {
                (vec![], vec![length])
            } else {
                (vec![length], vec![])
            };
            assert_eq!(
                (
                    named.font().collect::<Vec<_>>(),
                    named.root_font().collect::<Vec<_>>()
                ),
                expected,
                "{unit}"
            );
            assert!(named.fonts() && !named.containers());

            let known = FontLengths::UNKNOWN.with(length, 7.0);
            let environment = if owner_is_root {
                environment().with_root_font(known)
            } else {
                environment().with_font(known)
            };
            assert_eq!(waiting.resolve_relative(environment).to_string(), "15px");
        }
    }
}

#[test]
fn a_length_without_a_measured_font_takes_a_share_of_its_size() {
    let assumed = FontLengths::of_size(20.0).assumed();
    for (unit, px) in [
        ("em", 20.0),
        ("lh", 24.0),
        ("ch", 10.0),
        ("cap", 14.0),
        ("ex", 10.0),
        ("ic", 20.0),
    ] {
        let value = parse(&format!("1{unit}"));
        let resolved = value.resolve_relative(environment().with_font(assumed));
        assert_eq!(resolved.to_string(), format!("{px}px"));
        assert!((value.to_px(20.0, 16.0, 0.0) - px).abs() < 0.001);
        let root = parse(&format!("1r{unit}"));
        assert!((root.to_px(16.0, 20.0, 0.0) - px).abs() < 0.001);
    }
}

#[test]
fn each_font_fact_has_its_own_place_in_a_sum() {
    let value = parse("calc(1ex + 1ch + 1cap + 1em + 1rem + 1rex + 1vw)");
    let resolved = value.resolve_relative(
        environment()
            .with_font(
                FontLengths::of_size(20.0)
                    .with(FontLength::ZeroAdvance, 5.0)
                    .with(FontLength::CapHeight, 11.0)
                    .with(FontLength::XHeight, 7.0),
            )
            .with_root_font(FontLengths::of_size(10.0).with(FontLength::XHeight, 4.0)),
    );
    assert_eq!(resolved.to_string(), "65px");
}

#[test]
fn a_comparison_keeps_only_what_it_cannot_settle() {
    let value = parse("max(2em, 10%)");
    let resolved = value.resolve_relative(environment().with_font(FontLengths::of_size(20.0)));
    assert_eq!(resolved.to_string(), "max(40px, 10%)");
    let settled = parse("max(2em, 3rem)").resolve_relative(
        environment()
            .with_font(FontLengths::of_size(20.0))
            .with_root_font(FontLengths::of_size(10.0)),
    );
    assert_eq!(settled.to_string(), "40px");
}

#[test]
fn a_container_unit_says_that_it_needs_a_container() {
    let missing = Cell::new(MissingLengths::default());
    let _ = parse("5cqw").resolve_relative(environment().noting(&missing));
    assert!(missing.get().containers() && !missing.get().fonts());
}
