use livery::cascade::parse_declaration_block;
use livery::values::{EdgeOffset, Interpolate, LengthPercentage, PositionX};
use livery::{
    ComputedValues, InlineShorthandExpansion, PropertyId, PropertyValue,
    canonicalize_specified_value, classify_specified_shorthand, computed_shorthand,
};

fn text(name: &str, value: &str) -> Option<String> {
    canonicalize_specified_value(name, value)
}

fn same(name: &str, values: &[&str]) {
    for value in values {
        assert_eq!(text(name, value).as_deref(), Some(*value), "{name}");
    }
}

fn written(name: &str, values: &[(&str, &str)]) {
    for (value, expected) in values {
        assert_eq!(
            text(name, value).as_deref(),
            Some(*expected),
            "{name}: {value}"
        );
    }
}

fn refused(name: &str, values: &[&str]) {
    for value in values {
        assert_eq!(text(name, value), None, "{name}: {value}");
    }
}

fn longhand(value: &str, name: &str) -> String {
    let InlineShorthandExpansion::Expanded(parts) =
        classify_specified_shorthand("background", value)
    else {
        panic!("{value}");
    };
    let part = parts.into_iter().find(|part| part.name == name);
    part.unwrap_or_else(|| panic!("{name}")).value
}

fn styled(css: &str) -> ComputedValues {
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    let mut values = ComputedValues::default();
    for declaration in block.declarations {
        let livery::cascade::DeclaredValue::Value(value) = declaration.value else {
            panic!("{css}");
        };
        values.set(declaration.property, value).unwrap();
    }
    values
}

#[test]
fn positions_take_one_to_four_words_and_are_written_across_then_down() {
    same(
        "background-position",
        &[
            "-2% -3%",
            "5% top",
            "center 6px",
            "right 9%",
            "left 10px center",
            "right 11% bottom",
            "left 12px top 13px",
            "left bottom",
            "right top 14%",
            "0% 0%",
            "center 0%",
            "1px 2px, right bottom",
        ],
    );
    written(
        "background-position",
        &[
            ("1px", "1px center"),
            ("center", "center center"),
            ("center left", "left center"),
            ("center right 7%", "right 7% center"),
            ("bottom", "center bottom"),
            ("top 15px center", "center top 15px"),
            ("bottom 16% left", "left bottom 16%"),
            ("top 17px right 18px", "right 18px top 17px"),
            ("bottom right 19%", "right 19% bottom"),
        ],
    );
    refused(
        "background-position",
        &[
            "",
            "left right",
            "top bottom",
            "1% center 2px",
            "right 7% 50%",
            "50% top 8px",
            "left 10px 50%",
            "right 19% 100%",
            "center 10px left",
            "x-start",
            "1px 2px,",
        ],
    );
}

#[test]
fn each_axis_has_a_property_of_its_own() {
    same(
        "background-position-x",
        &[
            "center",
            "left",
            "x-end",
            "-20%, 10px",
            "right 10px",
            "0.5em, x-start 2px",
        ],
    );
    same(
        "background-position-y",
        &["center, top, bottom", "y-start", "bottom -10px"],
    );
    refused(
        "background-position-x",
        &[
            "top",
            "y-start",
            "center 10px",
            "20% left",
            "right left",
            "left, center right",
        ],
    );
    refused(
        "background-position-y",
        &["left", "x-end", "20% top", "top, center bottom"],
    );
    let values = styled("background-position: right 10px top, 5px");
    assert_eq!(
        values.get(PropertyId::BackgroundPositionX).to_css_string(),
        "right 10px, 5px"
    );
    assert_eq!(
        values.get(PropertyId::BackgroundPositionY).to_css_string(),
        "top, center"
    );
}

#[test]
fn a_place_from_the_start_of_a_line_turns_with_the_text() {
    let place = |css: &str| css.parse::<PositionX>().unwrap();
    assert_eq!(place("x-start 10px").to_px(16.0, 100.0, false), 10.0);
    assert_eq!(place("x-start 10px").to_px(16.0, 100.0, true), 90.0);
    assert_eq!(place("x-end").to_px(16.0, 100.0, true), 0.0);
    assert_eq!(place("left 10px").to_px(16.0, 100.0, true), 10.0);
}

#[test]
fn sizes_repeats_boxes_and_clips_are_lists() {
    written(
        "background-size",
        &[
            ("1px", "1px auto"),
            ("auto auto", "auto"),
            ("AUTO 4%", "auto 4%"),
        ],
    );
    same("background-size", &["auto 1px, 2% 3%, contain", "cover"]);
    refused(
        "background-size",
        &["-1px", "2% -3%", "1px 2px 3px", "cover 1px"],
    );
    written(
        "background-repeat",
        &[
            ("repeat repeat", "repeat"),
            ("repeat no-repeat", "repeat-x"),
        ],
    );
    same(
        "background-repeat",
        &["repeat space, round no-repeat, repeat-x"],
    );
    refused(
        "background-repeat",
        &["repeat repeat-x", "repeat-y round", "repeat space round"],
    );
    same(
        "background-origin",
        &["border-box, padding-box, content-box"],
    );
    refused("background-origin", &["text", "border-area"]);
    same(
        "background-attachment",
        &["scroll, fixed, local, fixed, scroll"],
    );
    written(
        "background-clip",
        &[("text border-area", "border-area text")],
    );
    same(
        "background-clip",
        &["border-area text, content-box", "text", "border-area"],
    );
    refused(
        "background-clip",
        &["text text", "border", "text content-box", "margin-box"],
    );
}

#[test]
fn images_keep_color_words_for_scripts() {
    same(
        "background-image",
        &[
            "none, url(\"a.png\")",
            "linear-gradient(red, currentcolor 20%), none",
        ],
    );
    refused("background-image", &["none, auto", "red", "none none"]);
}

#[test]
fn the_shorthand_says_only_what_was_chosen() {
    written(
        "background",
        &[
            ("yellow", "yellow"),
            (
                "no-repeat url(/favicon.ico)",
                "url(\"/favicon.ico\") no-repeat",
            ),
            (
                "url(/a) no-repeat, url(/b) no-repeat",
                "url(\"/a\") no-repeat, url(\"/b\") no-repeat",
            ),
            (
                "url(\"/a\") 0% 0% / 10rem",
                "url(\"/a\") 0% 0% / 10rem auto",
            ),
            (
                "url(/a) top left no-repeat, url(/a) center / 100% 100% no-repeat, url(/a) white",
                "url(\"/a\") left top no-repeat, url(\"/a\") center center / 100% 100% no-repeat, url(\"/a\") white",
            ),
            ("padding-box border-box", "none"),
            ("border-box", "border-box"),
            ("border-box content-box", "border-box content-box"),
            ("border-area border-box", "border-area"),
            ("border-area padding-box", "padding-box border-area"),
            ("text border-area", "border-area text"),
            ("none", "none"),
            ("none, red", "none, red"),
            ("inherit", "inherit"),
        ],
    );
    refused(
        "background",
        &[
            "",
            "red, green",
            "black 0 url(https://example.invalid/) / cover",
            "/ cover",
            "none none",
            "border-box padding-box content-box",
            "text border-box content-box",
            "red red",
        ],
    );
}

#[test]
fn the_shorthand_sets_every_longhand() {
    let long = "url(\"x\") 1px 2px / 3px 4px space round local padding-box content-box, \
                rgb(5, 6, 7) url(\"x\") 1px 2px / 3px 4px space round local padding-box content-box";
    for (name, expected) in [
        ("background-color", "rgb(5, 6, 7)"),
        ("background-image", "url(\"x\"), url(\"x\")"),
        ("background-position-x", "1px, 1px"),
        ("background-position-y", "2px, 2px"),
        ("background-size", "3px 4px, 3px 4px"),
        ("background-repeat", "space round, space round"),
        ("background-attachment", "local, local"),
        ("background-origin", "padding-box, padding-box"),
        ("background-clip", "content-box, content-box"),
    ] {
        assert_eq!(longhand(long, name), expected, "{name}");
    }
    assert_eq!(longhand("border-area", "background-origin"), "border-box");
    assert_eq!(
        longhand("border-area text", "background-clip"),
        "border-area text"
    );
    assert_eq!(longhand("content-box", "background-clip"), "content-box");
    assert_eq!(longhand("none", "background-color"), "transparent");
}

#[test]
fn computed_lists_are_as_long_as_the_list_of_images() {
    let values = styled(
        "background-image: none, none, none; background-position: 12px 13px, 50% 6px; \
         background-size: contain; background-repeat: repeat-x, repeat, round, space; \
         background-clip: border-area text, content-box; background-origin: border-box; \
         background-attachment: scroll, fixed",
    );
    for (property, expected) in [
        (PropertyId::BackgroundPositionX, "12px, 50%, 12px"),
        (PropertyId::BackgroundPositionY, "13px, 6px, 13px"),
        (PropertyId::BackgroundSize, "contain, contain, contain"),
        (PropertyId::BackgroundRepeat, "repeat-x, repeat, round"),
        (
            PropertyId::BackgroundClip,
            "border-area text, content-box, border-area text",
        ),
        (
            PropertyId::BackgroundOrigin,
            "border-box, border-box, border-box",
        ),
        (PropertyId::BackgroundAttachment, "scroll, fixed, scroll"),
    ] {
        assert_eq!(values.get_layered(property).to_css_string(), expected);
    }
    assert_eq!(
        computed_shorthand("background-position", &values).as_deref(),
        Some("12px 13px, 50% 6px, 12px 13px")
    );
}

#[test]
fn a_place_measured_from_a_side_gives_its_partner_a_side_too() {
    let values = styled("background-position-x: right 10px; background-position-y: 50%");
    assert_eq!(
        computed_shorthand("background-position", &values).as_deref(),
        Some("right 10px top 50%")
    );
}

#[test]
fn lists_of_different_lengths_repeat_until_they_meet() {
    let list = |css: &str| PropertyValue::parse(PropertyId::BackgroundSize, css).unwrap();
    let (PropertyValue::BackgroundSizeList(from), PropertyValue::BackgroundSizeList(to)) = (
        list("0px 0px, 80px 0px"),
        list("40px 40px, 80px 80px, 0px 80px"),
    ) else {
        panic!("sizes");
    };
    assert_eq!(
        from.interpolate(&to, 0.5).to_string(),
        "20px 20px, 80px 40px, 0px 40px, 60px 20px, 40px 40px, 40px 40px"
    );
    let (PropertyValue::BackgroundSizeList(from), PropertyValue::BackgroundSizeList(to)) = (
        list("0px auto, 0px 0px, contain, cover"),
        list("40px auto, 40px 40px, contain, cover"),
    ) else {
        panic!("sizes");
    };
    assert_eq!(
        from.interpolate(&to, 0.25).to_string(),
        "10px auto, 10px 10px, contain, cover"
    );
    let halfway = "x-start 10px"
        .parse::<PositionX>()
        .unwrap()
        .interpolate(&"x-start 20px".parse().unwrap(), 0.5);
    assert!(halfway.follows_writing);
    assert!(matches!(
        halfway.offset,
        EdgeOffset::FromStart(LengthPercentage::Length(length)) if length.value == 15.0
    ));
}
