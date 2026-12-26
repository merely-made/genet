use livery::media::SystemPalette;
use livery::values::{
    AutoColor, BoxShadow, Color, ColorScheme, CommaList, ComputedColor, SystemColor,
    UsedColorContext,
};
use livery::{ComputedValues, PropertyId, PropertyValue, ValueType};

fn former_all_property_projection(
    source: &ComputedValues,
    context: UsedColorContext,
) -> ComputedValues {
    let mut result = source.clone();
    for &property in PropertyId::ALL {
        let value = match result.get(property) {
            PropertyValue::Color(color) => {
                PropertyValue::Color(ComputedColor::Absolute(color.resolve_used(context)))
            },
            PropertyValue::AutoColor(color) => {
                let used = if property == PropertyId::OutlineColor {
                    color.used_outline(source.outline_style, &source.accent_color, context)
                } else {
                    color.used_accent(context)
                };
                PropertyValue::AutoColor(AutoColor::Color(ComputedColor::Absolute(used)))
            },
            PropertyValue::ImageList(images) => {
                let [image] = images.items() else {
                    panic!("one image");
                };
                let mut image = image.clone();
                image.change_colors(&mut |color| {
                    *color = ComputedColor::Absolute(color.resolve_used(context));
                });
                PropertyValue::ImageList(CommaList::one(image))
            },
            PropertyValue::BoxShadow(mut shadows) => {
                shadows.change_colors(&mut |color| {
                    *color = ComputedColor::Absolute(color.resolve_used(context));
                });
                PropertyValue::BoxShadow(shadows)
            },
            PropertyValue::TextShadow(mut shadows) => {
                shadows.change_colors(&mut |color| {
                    *color = ComputedColor::Absolute(color.resolve_used(context));
                });
                PropertyValue::TextShadow(shadows)
            },
            value => value,
        };
        result.set(property, value).unwrap();
    }
    result
}

fn populated_style(color: &str, image: &str, shadow: &str) -> ComputedValues {
    let mut values = ComputedValues::default();
    let mut families = [0, 0, 0];
    let text_shadow = format!("1px 2px 3px {color}");
    for &property in PropertyId::ALL {
        let metadata = property.metadata();
        let css = match metadata.value_type {
            ValueType::Color => {
                families[0] += 1;
                color
            },
            ValueType::ImageList => {
                families[1] += 1;
                image
            },
            ValueType::BoxShadow => {
                families[2] += 1;
                shadow
            },
            ValueType::TextShadow => &text_shadow,
            _ => {
                if let Some(value) = metadata
                    .seed_values
                    .iter()
                    .rev()
                    .find_map(|css| PropertyValue::parse(property, css).ok())
                {
                    values.set(property, value).unwrap();
                }
                continue;
            },
        };
        let value = PropertyValue::parse(property, css)
            .unwrap_or_else(|error| panic!("{}: {css}: {error:?}", metadata.name));
        values.set(property, value).unwrap();
    }
    assert!(
        families.into_iter().all(|count| count > 0),
        "exercise every supported color-bearing family"
    );
    values
}

fn palette() -> SystemPalette {
    let mut palette = SystemPalette::default();
    for (index, system) in SystemColor::ALL.into_iter().enumerate() {
        for (scheme, offset) in [(ColorScheme::Light, 16), (ColorScheme::Dark, 128)] {
            let channel = index + offset;
            let css = format!("#{channel:02x}4567");
            palette.set(scheme, system, css.parse::<Color>().unwrap());
        }
    }
    palette
}

#[test]
fn generated_used_colors_match_former_all_property_projection() {
    let mut colors = vec![
        "#2468ac".to_owned(),
        "currentcolor".to_owned(),
        "color-mix(in srgb, currentcolor 25%, Canvas 75%)".to_owned(),
        "rgb(from currentcolor r g b)".to_owned(),
        "alpha(from currentcolor / 0.5)".to_owned(),
        "color-layers(currentcolor)".to_owned(),
        "contrast-color(currentcolor)".to_owned(),
    ];
    colors.extend(
        SystemColor::ALL
            .into_iter()
            .map(|color| color.css_name().to_owned()),
    );
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let context = UsedColorContext::with_palette("#bf5218".parse().unwrap(), palette(), scheme);
        for color in &colors {
            let image = format!("linear-gradient({color}, Canvas)");
            let shadow = format!("inset 1px 2px 3px 4px {color}");
            let source = populated_style(color, &image, &shadow);
            let preserved = source.clone();
            let expected = former_all_property_projection(&source, context);
            let mut actual = source.clone();
            actual.resolve_used_colors_in_place(context);
            for &property in PropertyId::ALL {
                assert_eq!(
                    actual.get(property),
                    expected.get(property),
                    "{} with {color}, {scheme:?}",
                    property.metadata().name
                );
            }
            assert_eq!(
                source, preserved,
                "projection must not alter the retained source"
            );
            let resolved = actual.clone();
            actual.resolve_used_colors_in_place(context);
            assert_eq!(actual, resolved, "absolute used colors are idempotent");
        }
    }
}

#[test]
fn generated_used_colors_follow_supplied_foreground_and_palette() {
    let foreground: Color = "#b83535".parse().unwrap();
    let palette = palette();
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let context = UsedColorContext::with_palette(foreground, palette, scheme);
        let mut current = populated_style(
            "currentcolor",
            "linear-gradient(currentcolor, currentcolor)",
            "1px 2px currentcolor",
        );
        current.resolve_used_colors_in_place(context);
        for &property in PropertyId::ALL {
            match current.get(property) {
                PropertyValue::Color(color) => {
                    assert_eq!(color, ComputedColor::Absolute(foreground))
                },
                PropertyValue::ImageList(images) => {
                    let expected = ComputedColor::Absolute(foreground);
                    let mut stops = images.items()[0].colors();
                    assert!(stops.all(|color| *color == expected));
                },
                PropertyValue::BoxShadow(shadows) => {
                    let expected = ComputedColor::Absolute(foreground);
                    assert_eq!(*shadows.items()[0].color(), expected);
                },
                PropertyValue::TextShadow(shadows) => {
                    let expected = ComputedColor::Absolute(foreground);
                    assert_eq!(*shadows.items()[0].color(), expected);
                },
                _ => {},
            }
        }
        for system in SystemColor::ALL {
            let css = system.css_name();
            let mut values = populated_style(
                css,
                &format!("linear-gradient({css}, {css})"),
                &format!("1px 2px {css}"),
            );
            values.resolve_used_colors_in_place(context);
            let expected = ComputedColor::Absolute(palette.get(scheme, system));
            assert_eq!(values.color, expected);
            let stops: Vec<_> = values.background_image.items()[0].colors().collect();
            assert_eq!(stops, [&expected, &expected]);
            for shadows in [values.box_shadow.items(), values.text_shadow.items()] {
                assert_eq!(*shadows[0].color(), expected);
            }
        }
    }
}

#[test]
fn generated_used_colors_preserve_non_color_image_and_shadow_forms() {
    let context = UsedColorContext::legacy("#369abc".parse().unwrap());
    for image in ["none", "url(https://example.invalid/retained-image.png)"] {
        let source = populated_style("currentcolor", image, "none");
        let mut actual = source.clone();
        actual.resolve_used_colors_in_place(context);
        assert_eq!(actual, former_all_property_projection(&source, context));
        assert_eq!(actual.background_image, source.background_image);
        assert_eq!(actual.box_shadow, BoxShadow::NONE);
    }
}
