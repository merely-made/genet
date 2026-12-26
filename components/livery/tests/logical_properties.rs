use livery::cascade::{
    CascadeLayer, ColorComputeContext, MatchedCustomDeclaration, MatchedDeclaration, Origin,
    Specificity, cascade_reporting_inheritance, parse_declaration_block,
};
use livery::{ComputedValues, PropertyId, PropertySet, PropertyValue};

fn cascade(parent: Option<&ComputedValues>, css: &str) -> (ComputedValues, PropertySet) {
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    let declarations = block.declarations.into_iter().zip(0..);
    let declarations = declarations.map(|(declaration, source_order)| MatchedDeclaration {
        declaration,
        origin: Origin::Author,
        tree: 0,
        layer: CascadeLayer::Unlayered,
        specificity: Specificity(1),
        source_order,
        source_url: None,
        occurrence: None,
    });
    let custom = block.custom.into_iter().zip(0..);
    let custom = custom.map(|(declaration, source_order)| MatchedCustomDeclaration {
        declaration,
        origin: Origin::Author,
        tree: 0,
        layer: CascadeLayer::Unlayered,
        specificity: Specificity(1),
        source_order,
    });
    let (computed, _, taken) = cascade_reporting_inheritance(
        parent,
        None,
        &declarations.collect::<Vec<_>>(),
        &custom.collect::<Vec<_>>(),
        ColorComputeContext::default(),
        |url, _| url.to_owned(),
    );
    (computed, taken)
}

fn margins(style: &ComputedValues) -> [PropertyValue; 4] {
    [
        PropertyId::MarginTop,
        PropertyId::MarginRight,
        PropertyId::MarginBottom,
        PropertyId::MarginLeft,
    ]
    .map(|side| style.get(side))
}

#[test]
fn a_logical_side_and_its_physical_side_share_one_order() {
    for (css, physical) in [
        (
            "margin-left: 1px; margin-inline-start: 2px",
            "margin-left: 2px",
        ),
        (
            "margin-inline-start: 2px; margin-left: 1px",
            "margin-left: 1px",
        ),
        (
            "margin-inline-start: 2px !important; margin-left: 1px",
            "margin-left: 2px",
        ),
        ("margin-inline-start: 2px; margin: 1px", "margin: 1px"),
        (
            "margin-inline-start: 2px; direction: rtl",
            "margin-right: 2px",
        ),
        (
            "margin-inline-start: 2px; margin-block-start: 3px; writing-mode: vertical-rl",
            "margin-top: 2px; margin-right: 3px",
        ),
        (
            "--gap: 4px; --way: rtl; margin-inline-end: var(--gap); direction: var(--way)",
            "margin-left: 4px",
        ),
        (
            "margin-left: 1px; margin-inline-start: var(--none)",
            "margin: 0",
        ),
    ] {
        let (computed, _) = cascade(None, css);
        assert_eq!(
            margins(&computed),
            margins(&cascade(None, physical).0),
            "{css}"
        );
    }
}

#[test]
fn every_logical_property_lands_on_the_side_it_names() {
    let physical = [
        PropertyId::PaddingTop,
        PropertyId::PaddingRight,
        PropertyId::PaddingBottom,
        PropertyId::PaddingLeft,
        PropertyId::MinWidth,
        PropertyId::MinHeight,
        PropertyId::MaxWidth,
        PropertyId::MaxHeight,
        PropertyId::OverflowX,
        PropertyId::OverflowY,
        PropertyId::BorderTopLeftRadius,
        PropertyId::BorderTopRightRadius,
        PropertyId::BorderBottomRightRadius,
        PropertyId::BorderBottomLeftRadius,
        PropertyId::BorderTopWidth,
        PropertyId::BorderRightWidth,
        PropertyId::BorderBottomWidth,
        PropertyId::BorderLeftWidth,
    ];
    let logical = "padding-block: 1px 2px; padding-inline: 3px 4px; min-inline-size: 5px; \
         max-block-size: 6px; overflow-inline: hidden; overflow-block: scroll; \
         border-start-start-radius: 7px; border-start-end-radius: 8px; \
         border-end-start-radius: 9px; border-end-end-radius: 10px; \
         border-block: 1px solid; border-inline-start: 2px solid; border-inline-end: 3px solid;";
    for (flow, expected) in [
        (
            "",
            "padding: 1px 4px 2px 3px; min-width: 5px; max-height: 6px; \
             overflow: hidden scroll; border-radius: 7px 8px 10px 9px; \
             border-style: solid; border-width: 1px 3px 1px 2px",
        ),
        (
            "direction: rtl",
            "padding: 1px 3px 2px 4px; min-width: 5px; max-height: 6px; \
             overflow: hidden scroll; border-radius: 8px 7px 9px 10px; \
             border-style: solid; border-width: 1px 2px 1px 3px",
        ),
        (
            "writing-mode: vertical-rl",
            "padding: 3px 1px 4px 2px; min-height: 5px; max-width: 6px; \
             overflow: scroll hidden; border-radius: 9px 7px 8px 10px; \
             border-style: solid; border-width: 2px 1px 3px 1px",
        ),
        (
            "writing-mode: vertical-lr; direction: rtl",
            "padding: 4px 2px 3px 1px; min-height: 5px; max-width: 6px; \
             overflow: scroll hidden; border-radius: 8px 10px 9px 7px; \
             border-style: solid; border-width: 3px 1px 2px 1px",
        ),
    ] {
        let (computed, _) = cascade(None, &format!("{logical} {flow}"));
        let (expected, _) = cascade(None, expected);
        for property in physical {
            assert_eq!(
                computed.get(property),
                expected.get(property),
                "{flow}: {property:?}"
            );
        }
    }
}

#[test]
fn a_logical_property_keeps_what_was_declared_for_it() {
    let (computed, _) = cascade(None, "margin-inline-start: 2px; margin-left: 1px");
    for (side, value) in [
        (PropertyId::MarginInlineStart, "2px"),
        (PropertyId::MarginLeft, "1px"),
    ] {
        let value = PropertyValue::parse(side, value).unwrap();
        assert_eq!(computed.get(side), value);
    }
}

#[test]
fn an_inherited_logical_side_is_the_parents_side_in_the_childs_direction() {
    let (parent, _) = cascade(None, "margin-right: 5px; margin-left: 7px");
    let css = "margin-inline-start: inherit; direction: rtl";
    let (child, taken) = cascade(Some(&parent), css);
    assert_eq!(
        margins(&child),
        margins(&cascade(None, "margin-right: 5px").0)
    );
    assert!(taken.contains(PropertyId::MarginRight));
    assert!(taken.contains(PropertyId::MarginInlineStart));
    assert!(!taken.contains(PropertyId::MarginLeft));
}
