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
