use livery::values::{
    Image, ImageOption, RelativeLengthEnvironment, ResolveViewport, SpecifiedColor,
};

fn written(value: &str) -> Option<String> {
    let image = value.parse::<Image<SpecifiedColor>>().ok()?;
    let text = image.to_string();
    let again: Image<SpecifiedColor> = text.parse().unwrap();
    assert_eq!(again.to_string(), text, "{value}");
    Some(text)
}

fn computed(value: &str) -> String {
    value
        .parse::<Image>()
        .unwrap()
        .resolve_relative_lengths(RelativeLengthEnvironment::uniform_viewport(800.0, 600.0))
        .to_string()
}

fn same(value: &str) {
    assert_eq!(written(value).as_deref(), Some(value));
}

fn shortened(value: &str, text: &str) {
    assert_eq!(written(value).as_deref(), Some(text), "{value}");
}

fn refused(value: &str) {
    assert_eq!(written(value), None, "{value}");
}

const FUNCTIONS: [&str; 6] = [
    "linear-gradient",
    "repeating-linear-gradient",
    "radial-gradient",
    "repeating-radial-gradient",
    "conic-gradient",
    "repeating-conic-gradient",
];

#[test]
fn stops_take_up_to_two_places_and_hints_stand_between_them() {
    for function in FUNCTIONS {
        for stops in [
            "black",
            "black 0%",
            "black, white",
            "black 0, white",
            "black 0%, white 100%",
            "black 50%, green 10%, white 100%",
            "black, 25%, white",
            "black 0%, 15%, green 50%, 60%, white 100%",
            "black 0% 50%, white 50% 100%",
            "black 0% calc(100% / 5), 25%, green 30% 60%, calc(100% * 3 / 4), white calc(100% - 20%) 100%",
        ] {
            assert!(
                written(&format!("{function}({stops})")).is_some(),
                "{function}({stops})"
            );
        }
        for stops in [
            "",
            "black, 25%",
            "black, invalid",
            "black, , white",
            "black, white, 75%",
            "black, 25% 50%, white",
            "black, 25%, 50%, white",
            "black 10% 25% 50%, white",
            ",black, white",
            "0%, black, white",
        ] {
            refused(&format!("{function}({stops})"));
        }
    }
    same("linear-gradient(red 10% 20%, 30%, blue 40px)");
}

#[test]
fn the_line_says_only_what_differs_from_downward() {
    same("linear-gradient(30deg, red, blue)");
    same("linear-gradient(to right bottom, red, blue)");
    shortened(
        "linear-gradient(to bottom, red, blue)",
        "linear-gradient(red, blue)",
    );
    shortened(
        "linear-gradient(to bottom right, red, blue)",
        "linear-gradient(to right bottom, red, blue)",
    );
    shortened(
        "linear-gradient(0, red, blue)",
        "linear-gradient(0deg, red, blue)",
    );
    refused("linear-gradient(to, red, blue)");
    refused("linear-gradient(to top bottom, red, blue)");
    refused("linear-gradient(10px, red, blue)");
    refused("linear-gradient(red calc(50% + 30deg), blue)");
}

#[test]
fn rings_take_a_shape_a_size_and_a_center() {
    same("radial-gradient(50px, red, blue)");
    same("radial-gradient(circle, red, blue)");
    same("radial-gradient(circle closest-side at 10px 20%, red, blue)");
    shortened(
        "radial-gradient(circle 50px, red, blue)",
        "radial-gradient(50px, red, blue)",
    );
    shortened(
        "radial-gradient(ellipse 50% 40em, red, blue)",
        "radial-gradient(50% 40em, red, blue)",
    );
    shortened(
        "radial-gradient(ellipse, red, blue)",
        "radial-gradient(red, blue)",
    );
    shortened(
        "radial-gradient(farthest-corner, red, blue)",
        "radial-gradient(red, blue)",
    );
    shortened(
        "radial-gradient(at center, red, blue)",
        "radial-gradient(red, blue)",
    );
    shortened(
        "radial-gradient(at 10%, red, blue)",
        "radial-gradient(at 10% center, red, blue)",
    );
    shortened(
        "radial-gradient(at bottom 10% right 20%, red, blue)",
        "radial-gradient(at right 20% bottom 10%, red, blue)",
    );
    for value in [
        "radial-gradient(circle 10%, red, blue)",
        "radial-gradient(ellipse 10px, red, blue)",
        "radial-gradient(circle 10px 20px, red, blue)",
        "radial-gradient(-10px, red, blue)",
        "radial-gradient(at top 0px, red, blue)",
        "radial-gradient(at center left 1px, red, blue)",
        "radial-gradient(at right 3% center, red, blue)",
        "radial-gradient(red calc(50% + 30deg), blue)",
    ] {
        refused(value);
    }
}

#[test]
fn turns_mix_angles_and_percentages() {
    same("conic-gradient(from 30deg, red, blue)");
    same("conic-gradient(from 0.25turn at left 10px top 50em, red 90deg, blue 0.5turn)");
    shortened(
        "conic-gradient(from 0deg at 50% 50%, red, blue)",
        "conic-gradient(red, blue)",
    );
    for (value, text) in [
        (
            "red, calc(0deg + 100%), blue",
            "red, calc(100% + 0deg), blue",
        ),
        ("red calc(0deg + 100%), blue", "red calc(100% + 0deg), blue"),
        ("red calc(90deg + 50%), blue", "red calc(50% + 90deg), blue"),
        ("red calc(90deg + 0%), blue", "red calc(0% + 90deg), blue"),
        (
            "red calc(100% - 45deg), blue",
            "red calc(100% - 45deg), blue",
        ),
        (
            "red calc(0.25turn + 50%), blue",
            "red calc(50% + 90deg), blue",
        ),
    ] {
        for function in ["conic-gradient", "repeating-conic-gradient"] {
            shortened(
                &format!("{function}({value})"),
                &format!("{function}({text})"),
            );
        }
    }
    refused("conic-gradient(from calc(50% + 30deg), red, blue)");
    refused("conic-gradient(red calc(50% + 0), blue)");
    refused("conic-gradient(red 10px, blue)");
    refused("conic-gradient(red calc(50% + 10px), blue)");
}

#[test]
fn the_color_space_is_said_when_the_colors_do_not_imply_it() {
    let shapes = [
        ("linear-gradient", ["30deg", "to right bottom"]),
        ("radial-gradient", ["50px", "at right center"]),
        ("conic-gradient", ["from 30deg", "at left 10px top 50em"]),
    ];
    for (function, shapes) in shapes {
        for space in [
            "lab",
            "oklab",
            "srgb",
            "srgb-linear",
            "xyz-d50",
            "xyz",
            "hsl",
            "oklch",
        ] {
            let spelled = if space == "xyz" { "xyz-d65" } else { space };
            for (stops, implied) in [
                ("red, blue", "srgb"),
                ("red, 50%, blue", "srgb"),
                ("color(srgb 1 0 0), blue", "oklab"),
            ] {
                let text = if spelled == implied {
                    String::new()
                } else {
                    format!("in {spelled}")
                };
                let alone = if text.is_empty() {
                    String::new()
                } else {
                    format!("{text}, ")
                };
                shortened(
                    &format!("{function}(in {space}, {stops})"),
                    &format!("{function}({alone}{stops})"),
                );
                let after = if text.is_empty() {
                    text
                } else {
                    format!(" {text}")
                };
                for shape in shapes {
                    let text = format!("{function}({shape}{after}, {stops})");
                    shortened(&format!("{function}({shape} in {space}, {stops})"), &text);
                    shortened(&format!("{function}(in {space} {shape}, {stops})"), &text);
                }
            }
        }
        same(&format!("{function}(in hsl longer hue, red, blue)"));
        shortened(
            &format!("{function}(in hsl shorter hue, red, blue)"),
            &format!("{function}(in hsl, red, blue)"),
        );
        for prelude in [
            "",
            "in",
            "lab lab",
            "in lab shorter hue",
            "in hsl hue",
            "in hsl longer",
            "longer hue in hsl",
        ] {
            refused(&format!("{function}({prelude}, red, blue)"));
        }
        refused(&format!("{function}(red, blue, in lab)"));
    }
}

#[test]
fn computed_gradients_hold_absolute_lengths_and_colors() {
    assert_eq!(
        computed("radial-gradient(at bottom 10% right 20%, red, blue)"),
        "radial-gradient(at 80% 90%, rgb(255, 0, 0), rgb(0, 0, 255))"
    );
    assert_eq!(
        computed("radial-gradient(at center left, red, blue)"),
        "radial-gradient(at 0% 50%, rgb(255, 0, 0), rgb(0, 0, 255))"
    );
    assert_eq!(
        computed("radial-gradient(ellipse 50% 40vh, red 1vw, blue)"),
        "radial-gradient(50% 240px, rgb(255, 0, 0) 8px, rgb(0, 0, 255))"
    );
    assert_eq!(
        computed("conic-gradient(at right 10px top 20px, red, blue)"),
        "conic-gradient(at calc(100% - 10px) 20px, rgb(255, 0, 0), rgb(0, 0, 255))"
    );
    assert_eq!(
        computed("linear-gradient(to right, red, blue)"),
        "linear-gradient(to right, rgb(255, 0, 0), rgb(0, 0, 255))"
    );
}

#[test]
fn a_set_offers_images_by_density_and_type() {
    for (value, text) in [
        ("image-set(url(foo))", "image-set(url(\"foo\") 1x)"),
        (
            "-webkit-image-set(url(foo), url(bar) 2x)",
            "image-set(url(\"foo\") 1x, url(\"bar\") 2x)",
        ),
        (
            "image-set('a.png' 222dpi)",
            "image-set(url(\"a.png\") 222dpi)",
        ),
        (
            "image-set(url(a) calc(2x * 3))",
            "image-set(url(\"a\") calc(6dppx))",
        ),
        (
            "image-set(url(a) calc(-1 * 1x))",
            "image-set(url(\"a\") calc(-1dppx))",
        ),
        (
            "image-set(url(a) type('image/png') 1x)",
            "image-set(url(\"a\") 1x type(\"image/png\"))",
        ),
        (
            "image-set(url(\"x\") 1x type(\"a\\\"\"))",
            "image-set(url(\"x\") 1x type(\"a\\\"\"))",
        ),
    ] {
        shortened(value, text);
    }
    same("image-set(linear-gradient(black, white) 1x, url(\"example.png\") 4x)");
    for value in [
        "image-set()",
        "image-set(none, url(a) 1x)",
        "image-set(url(a) -1x)",
        "image-set(url(a) 1x 2x)",
        "image-set(url(a) calc(3 * 4))",
        "image-set(url(a) type(image/png))",
        "image-set(url(a) type('image/png' 'image/png'))",
        "image-set(image-set(url(a)) 2x)",
    ] {
        refused(value);
    }
    assert_eq!(
        computed("image-set('a' 48dpi, url(b) calc(-1 * 1x), linear-gradient(black, white))"),
        "image-set(url(\"a\") 0.5dppx, url(\"b\") 0dppx, linear-gradient(rgb(0, 0, 0), rgb(255, 255, 255)) 1dppx)"
    );
}

#[test]
fn the_screens_density_picks_from_a_set() {
    let set: Image = "image-set('one' 1x, 'three' 3x, 'two' 2x, 'odd' 1.5x type('image/odd'))"
        .parse()
        .unwrap();
    let picked = |density: f32| {
        let (image, offered) = set.chosen(density);
        (image.to_string(), offered)
    };
    assert_eq!(picked(1.0), ("url(\"one\")".to_owned(), 1.0));
    assert_eq!(picked(1.25), ("url(\"two\")".to_owned(), 2.0));
    assert_eq!(picked(3.0), ("url(\"three\")".to_owned(), 3.0));
    assert_eq!(picked(4.0), ("url(\"three\")".to_owned(), 3.0));
    let none: Image = "image-set('a' 0x, 'b' type('image/odd'))".parse().unwrap();
    assert!(none.chosen(1.0).0.is_none());
}

#[test]
fn urls_are_written_with_quotes_and_may_be_empty() {
    shortened("url(a.png)", "url(\"a.png\")");
    shortened("url( 'a b.png' )", "url(\"a b.png\")");
    shortened("url()", "url(\"\")");
    same("none");
    refused("url(a b)");
    refused("none none");
}

#[test]
fn an_option_keeps_its_density_when_it_is_read() {
    let set: Image = "image-set('a' 192dpi)".parse().unwrap();
    let Image::Set(options) = &set else {
        panic!("{set}");
    };
    let ImageOption { resolution, .. } = &options[0];
    assert!((resolution.value() - 2.0).abs() < 0.001);
}
