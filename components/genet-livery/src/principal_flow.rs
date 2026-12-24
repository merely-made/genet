use std::hash::Hash;

use buckram::FlowAxes;
use layout_dom_api::{LayoutDom, NodeKind};

use crate::StylePlane;

pub(crate) fn document_element<D: LayoutDom>(dom: &D) -> Option<D::NodeId> {
    let mut elements = dom
        .dom_children(dom.document())
        .filter(|child| dom.kind(*child) == NodeKind::Element);
    let root = elements.next()?;
    elements.next().is_none().then_some(root)
}

const HTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";

pub(crate) fn html_bodies<D: LayoutDom>(
    dom: &D,
    root: D::NodeId,
) -> impl Iterator<Item = D::NodeId> {
    let is_named = |id: D::NodeId, name: &str| {
        dom.element_name(id)
            .is_some_and(|qual| qual.ns.as_str() == HTML_NAMESPACE && qual.local.as_str() == name)
    };
    is_named(root, "html")
        .then(|| dom.dom_children(root))
        .into_iter()
        .flatten()
        .filter(move |child| dom.kind(*child) == NodeKind::Element && is_named(*child, "body"))
}

pub(crate) fn html_body<D: LayoutDom>(dom: &D, root: D::NodeId) -> Option<D::NodeId> {
    html_bodies(dom, root).next()
}

pub(crate) fn principal_flow<D>(dom: &D, styles: &StylePlane<D::NodeId>) -> FlowAxes
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(root) = document_element(dom) else {
        return FlowAxes::HORIZONTAL_LTR;
    };
    let Some(root_style) = styles.get(root) else {
        return FlowAxes::HORIZONTAL_LTR;
    };
    let body_style = html_body(dom, root)
        .and_then(|body| styles.get(body))
        .filter(|body| !root_style.contain.is_active() && !body.contain.is_active());
    crate::box_tree::flow_axes(body_style.unwrap_or(root_style))
}

#[cfg(test)]
mod tests {
    use buckram::{Direction, WritingMode};
    use genet_static_dom::StaticDocument;

    use super::*;
    use crate::{Device, InteractionStates, StyleSet, resolve_styles};

    fn flow_of(html: &str, css: &str) -> FlowAxes {
        let dom = StaticDocument::parse(html);
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[css]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        principal_flow(&dom, &styles)
    }

    const PAGE: &str = "<html><body><p>text</p></body></html>";

    #[test]
    fn body_writing_mode_and_direction_win_over_the_root() {
        assert_eq!(
            flow_of(
                PAGE,
                "html { writing-mode: vertical-lr; } body { writing-mode: vertical-rl; direction: rtl; }"
            ),
            FlowAxes::new(WritingMode::VerticalRl, Direction::Rtl)
        );
        assert_eq!(
            flow_of(
                PAGE,
                "html { writing-mode: vertical-lr; } body { writing-mode: horizontal-tb; }"
            ),
            FlowAxes::HORIZONTAL_LTR
        );
    }

    #[test]
    fn root_writing_mode_reaches_the_body_by_inheritance() {
        assert_eq!(
            flow_of(PAGE, "html { writing-mode: sideways-lr; }"),
            FlowAxes::new(WritingMode::SidewaysLr, Direction::Ltr)
        );
    }

    #[test]
    fn containment_on_html_or_body_stops_body_propagation() {
        for contained in ["html", "body"] {
            let css = format!(
                "html {{ writing-mode: vertical-lr; }} body {{ writing-mode: vertical-rl; }}                  {contained} {{ contain: layout; }}"
            );
            assert_eq!(
                flow_of(PAGE, &css),
                FlowAxes::new(WritingMode::VerticalLr, Direction::Ltr),
                "contain on {contained}"
            );
        }
    }

    #[test]
    fn default_is_horizontal_ltr() {
        assert_eq!(flow_of(PAGE, ""), FlowAxes::HORIZONTAL_LTR);
    }
}
