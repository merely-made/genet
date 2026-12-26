use std::collections::HashMap;

use layout_dom_api::{FormControl, LayoutDom, NodeKind};
use livery::values::{Display, Visibility};

use crate::{LiveryLayout, StylePlane, document::visible_generated_text};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TranslatedGeometry<'a> {
    pub border_rect: Option<(f32, f32, f32, f32)>,
    pub content_rect: Option<(f32, f32, f32, f32)>,
    pub translation: (f32, f32),
    pub ancestor_scroll: (f32, f32),
    pub rendered: bool,
    pub placement_visible: bool,
    pub generated_text: (&'a str, &'a str),
}

#[derive(Clone, Copy, Default)]
struct Inherited {
    translation: (f32, f32),
    scroll: (f32, f32),
    display_none: bool,
    placement_hidden: bool,
    parent_element_rendered: Option<bool>,
}

pub fn walk_translated_geometry<'a, D: LayoutDom>(
    dom: &D,
    styles: &'a StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    mut visit: impl FnMut(D::NodeId, TranslatedGeometry<'a>),
) {
    let mut pending = vec![(dom.document(), Inherited::default())];
    while let Some((node, inherited)) = pending.pop() {
        let style = styles.get(node);
        let fragment = fragments.get(node);
        let own_translation = style
            .zip(fragment)
            .and_then(|(style, fragment)| {
                style
                    .transform
                    .to_matrix(16.0, (fragment.width, fragment.height))
            })
            .map_or((0.0, 0.0), |matrix| (matrix.e, matrix.f));
        let translation = (
            inherited.translation.0 + own_translation.0,
            inherited.translation.1 + own_translation.1,
        );
        let display_none =
            inherited.display_none || style.is_some_and(|style| style.display == Display::None);
        let kind = dom.kind(node);
        let rendered = match kind {
            NodeKind::Document => true,
            NodeKind::Element => {
                !display_none && style.is_some_and(|style| style.visibility == Visibility::Visible)
            },
            _ => !display_none && inherited.parent_element_rendered.unwrap_or(true),
        };
        let placement_visible = !inherited.placement_hidden
            && (kind != NodeKind::Element
                || style.is_some_and(|style| {
                    style.display != Display::None && style.visibility == Visibility::Visible
                }));
        let generated_text = if display_none
            || crate::box_tree::is_replaced_element(dom, node)
            || FormControl::of(dom, node).is_some()
        {
            ("", "")
        } else {
            visible_generated_text(styles, node)
        };
        visit(
            node,
            TranslatedGeometry {
                border_rect: fragment.map(|fragment| {
                    (
                        fragment.x + translation.0 - inherited.scroll.0,
                        fragment.y + translation.1 - inherited.scroll.1,
                        fragment.width,
                        fragment.height,
                    )
                }),
                content_rect: style.zip(fragment).map(|(style, fragment)| {
                    let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
                    (
                        x + translation.0 - inherited.scroll.0,
                        y + translation.1 - inherited.scroll.1,
                        width,
                        height,
                    )
                }),
                translation,
                ancestor_scroll: inherited.scroll,
                rendered,
                placement_visible,
                generated_text,
            },
        );
        let own_scroll = scroll_offsets.get(&node).copied().unwrap_or_default();
        let children = Inherited {
            translation,
            scroll: (
                inherited.scroll.0 + own_scroll.0,
                inherited.scroll.1 + own_scroll.1,
            ),
            display_none,
            placement_hidden: !placement_visible,
            parent_element_rendered: if kind == NodeKind::Element {
                Some(rendered)
            } else {
                inherited.parent_element_rendered
            },
        };
        let nodes: Vec<_> = dom.flat_children(node).collect();
        pending.extend(nodes.into_iter().rev().map(|node| (node, children)));
    }
}
