use super::*;
use livery::{
    cascade::{Declaration, DeclaredValue},
    values::TextAlign,
};

/// A `th` whose parent leaves `text-align` alone is centered.
pub(super) fn centered<D: LayoutDom>(
    dom: &D,
    id: D::NodeId,
    parent: Option<&ComputedValues>,
) -> Option<MatchedDeclaration> {
    let is_head = dom.element_name(id).is_some_and(|name| {
        name.ns.as_str() == "http://www.w3.org/1999/xhtml" && name.local.as_str() == "th"
    });
    let left_alone = parent.is_some_and(|parent| parent.text_align == TextAlign::Start);
    (is_head && left_alone).then(|| MatchedDeclaration {
        declaration: Declaration {
            property: PropertyId::TextAlign,
            value: DeclaredValue::Value(PropertyValue::TextAlign(TextAlign::Center)),
            important: false,
        },
        origin: Origin::UserAgent,
        tree: 0,
        layer: CascadeLayer::Unlayered,
        specificity: Specificity(0),
        source_order: 0,
        source_url: None,
        occurrence: None,
    })
}
