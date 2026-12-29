use buckram::{QuirksElement, QuirksSizing};

use super::*;

pub(super) fn sizing<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    box_style: &CssBox<D::NodeId>,
    node: D::NodeId,
    computed: &ComputedValues,
    is_item: bool,
) -> QuirksSizing
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !styles.html_quirks_layout {
        return QuirksSizing::default();
    }
    let element = match dom.element_name(node) {
        Some(name) if name.ns.as_str() == "http://www.w3.org/1999/xhtml" => {
            match name.local.as_str() {
                "html" if crate::principal_flow::document_element(dom) == Some(node) => {
                    QuirksElement::Document
                },
                "body"
                    if crate::principal_flow::document_element(dom)
                        .and_then(|root| crate::principal_flow::html_body(dom, root))
                        == Some(node)
                        && box_style.display.outside == Some(DisplayOutside::Block)
                        && box_style.positioning.is_in_flow()
                        && box_style.float == FloatSide::None
                        && computed.column_span != livery::values::ColumnSpan::All =>
                {
                    QuirksElement::Body
                },
                _ => QuirksElement::Other,
            }
        },
        _ => QuirksElement::Other,
    };
    let percentage_height = !is_item
        && box_style.positioning.is_in_flow()
        && matches!(
            box_style.display.internal_table,
            None | Some(InternalTableRole::Grid)
        )
        && matches!(
            computed.height,
            CssSize::Value(CssLengthPercentage::Percentage(_))
        );
    QuirksSizing {
        element,
        percentage_height,
    }
}
