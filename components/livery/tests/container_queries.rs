use livery::cascade::Origin;
use livery::media::Device;
use livery::stylesheet::{ContainerSnapshot, CssRule, Stylesheet};
use livery::values::{ContainerType, FontLengths, WritingMode};

fn container(
    container_type: ContainerType,
    name: &str,
    width: f32,
    height: f32,
) -> ContainerSnapshot {
    ContainerSnapshot {
        names: vec![name.to_owned()],
        container_type,
        writing_mode: WritingMode::HorizontalTb,
        width,
        height,
        font: FontLengths::UNKNOWN,
        root_font: FontLengths::UNKNOWN,
    }
}

fn condition(query: &str) -> Option<String> {
    let sheet = Stylesheet::parse(&format!("@container {query} {{}}"), Origin::Author);
    let rule = sheet.items().first()?;
    rule.cssom_rule().condition_text()
}

fn matches(query: &str, containers: &[ContainerSnapshot]) -> bool {
    let sheet = Stylesheet::parse(&format!("@container {query} {{}}"), Origin::Author);
    let Some(CssRule::Container(rule)) = sheet.items().first() else {
        panic!("{query}");
    };
    rule.query()
        .matches(containers, &Device::screen(800.0, 600.0))
}

#[test]
fn conditions_are_written_in_one_form() {
    for (query, written) in [
        ("(  wiDTh  )", "(width)"),
        ("(   MAX-WIDTH:100px  )", "(max-width: 100px)"),
        ("(100px>WIDTH>10px)", "(100px > width > 10px)"),
        (
            "(calc(1em + 1px) >= width >= max(10em, 10px))",
            "(calc(1em + 1px) >= width >= max(10em, 10px))",
        ),
        (
            "(width),(height) ,--foo ,--bar",
            "(width), (height), --foo, --bar",
        ),
        ("  --NAMe   ", "--NAMe"),
        (
            "NAMe   (inline-sizE  < 1300px )",
            "NAMe (inline-size < 1300px)",
        ),
        ("\\!-name (width)", "\\!-name (width)"),
        ("name not (width)", "name not (width)"),
    ] {
        assert_eq!(condition(query).as_deref(), Some(written), "{query}");
    }
}

#[test]
fn a_malformed_condition_drops_the_rule() {
    for query in [
        "",
        "(width),",
        ",(width)",
        "(width),,(height)",
        "none (width)",
        "and (width)",
        "inherit (width)",
        "foo foo (width)",
        "\"foo\" (width)",
        "name screen and (width: 100px)",
    ] {
        assert_eq!(condition(query), None, "{query}");
    }
}

#[test]
fn any_condition_may_hold_and_an_unknown_feature_selects_no_container() {
    let size = [container(ContainerType::Size, "box", 200.0, 100.0)];
    for (query, holds) in [
        ("(width < 75px), (width > 150px)", true),
        ("(width < 75px), (height > 150px)", false),
        ("(foo: bar), (width)", true),
        ("(width > 0px) or (foo: bar)", false),
        ("(width > 0px) or foo(bar)", false),
        ("not (foo: bar)", false),
        ("(orientation: landscape)", true),
        ("(aspect-ratio: 2/1)", true),
        ("(min-aspect-ratio: 3/1)", false),
        ("(resolution: 1dppx)", false),
        ("box", true),
        ("other", false),
        ("other, box (width)", true),
    ] {
        assert_eq!(matches(query, &size), holds, "{query}");
    }
}

#[test]
fn a_query_finds_the_nearest_container_that_can_answer() {
    let nearest_first = [
        container(ContainerType::Normal, "plain", 10.0, 10.0),
        container(ContainerType::InlineSize, "line", 100.0, 50.0),
        container(ContainerType::Size, "box", 200.0, 400.0),
    ];
    for (query, holds) in [
        ("(width: 100px)", true),
        ("(height: 400px)", true),
        ("(orientation: portrait)", true),
        ("line (aspect-ratio)", false),
        ("plain", true),
        ("plain (width)", false),
    ] {
        assert_eq!(matches(query, &nearest_first), holds, "{query}");
    }
}
