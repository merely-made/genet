use std::{collections::HashMap, hash::Hash, ops::Range};

use document_session_api::authoring_reads::{AuthoringQuad, BoxQuads};
use layout_dom_api::{LayoutDom, flat_parent};
use livery::values::Margin;
use paint_list_api::PlaneTransform;

use crate::{LiveryLayout, StylePlane, layout, paint, placement};

pub struct AuthoringGeometry<'a, D: LayoutDom> {
    pub dom: &'a D,
    pub styles: &'a StylePlane<D::NodeId>,
    pub layout: &'a LiveryLayout<D::NodeId>,
    pub element_scroll: &'a HashMap<D::NodeId, (f32, f32)>,
    pub scroll: (f32, f32),
}

impl<D> AuthoringGeometry<'_, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn node_at_point(&self, [x, y]: [f32; 2]) -> Option<D::NodeId> {
        crate::hit_test_with_scroll(
            self.dom,
            self.styles,
            self.layout,
            self.element_scroll,
            x + self.scroll.0,
            y + self.scroll.1,
        )
    }

    pub fn box_quads(&self, node: D::NodeId) -> Vec<BoxQuads> {
        let Some(style) = self.styles.get(node) else {
            return Vec::new();
        };
        let Some(entered) = self.placement(node) else {
            return Vec::new();
        };
        let Some(geometry) = entered.geometry else {
            return Vec::new();
        };
        self.layout
            .outer_box_fragments(node)
            .map(|fragment| {
                let edges = layout::fragment_edges(style, fragment);
                let basis = fragment
                    .containing_fragment()
                    .and_then(|parent| self.layout.fragments().get(parent))
                    .map_or(self.layout.viewport.0, |parent| {
                        parent.logical_rect.inline_size
                    });
                let margin = |value| match value {
                    Margin::Auto => 0.0,
                    Margin::Value(value) => layout::signed_length_percentage_px(
                        value,
                        paint::used_font_size(style),
                        basis,
                    ),
                };
                let mut margins = fragment.used_margins().map_or_else(
                    || {
                        [
                            style.margin_top,
                            style.margin_right,
                            style.margin_bottom,
                            style.margin_left,
                        ]
                        .map(margin)
                    },
                    |used| [used.top, used.right, used.bottom, used.left],
                );
                for (side, present) in fragment.decoration_edges().into_iter().enumerate() {
                    if !present {
                        margins[side] = 0.0;
                    }
                }
                let border = [
                    fragment.x,
                    fragment.y,
                    fragment.x + fragment.width,
                    fragment.y + fragment.height,
                ];
                let padding = inset(border, edges.border);
                let content = inset(padding, edges.padding);
                let project = |rect| self.to_viewport(geometry.project_box(rect));
                BoxQuads {
                    margin: project(inset(border, margins.map(|width| -width))),
                    border: project(border),
                    padding: project(padding),
                    content: project(content),
                }
            })
            .collect()
    }

    pub fn text_position_at_point(&self, [x, y]: [f32; 2]) -> Option<(D::NodeId, usize)> {
        let frame = self.layout.text_frame()?;
        let hit = self.node_at_point([x, y])?;
        let point = [x + self.scroll.0, y + self.scroll.1];
        let mut placements = HashMap::new();
        let (source, display) = frame.authoring_position(|node| {
            if !self.dom.is_live(node) || !self.dom.kind(node).is_text() {
                return None;
            }
            if !self.under_hit(node, hit) {
                return None;
            }
            let placed = placements
                .entry(node)
                .or_insert_with(|| self.placement(node));
            let children = &placed.as_ref()?.children;
            if !children.shows(point[0], point[1]) {
                return None;
            }
            let local = crate::placement::unproject(&children.plane(), point)?;
            Some((local, self.vertical_text(node)))
        })?;
        let map = self.display_offsets(source, frame)?;
        Some((source, map.dom_offset(display)?))
    }

    fn under_hit(&self, text: D::NodeId, hit: D::NodeId) -> bool {
        let mut parent = flat_parent(self.dom, text);
        while let Some(node) = parent {
            if node == hit {
                return true;
            }
            parent = flat_parent(self.dom, node);
        }
        false
    }

    pub fn caret_quad(&self, node: D::NodeId, byte: usize) -> Option<AuthoringQuad> {
        if !self.dom.is_live(node) || !self.dom.text(node)?.is_char_boundary(byte) {
            return None;
        }
        let frame = self.layout.text_frame()?;
        let display = self.display_offsets(node, frame)?.display_offset(byte)?;
        let rect = frame.authoring_caret(node, display, self.vertical_text(node))?;
        let plane = self.placement(node)?.children.plane();
        self.project(&plane, rect)
    }

    pub fn range_text_rects(
        &self,
        ranges: &HashMap<D::NodeId, Range<usize>>,
    ) -> HashMap<D::NodeId, Vec<[f32; 4]>> {
        let Some(frame) = self.layout.text_frame() else {
            return HashMap::new();
        };
        let selected = ranges
            .iter()
            .filter_map(|(&node, bytes)| {
                let bytes = self
                    .display_offsets(node, frame)?
                    .selected_range(bytes.clone())?;
                Some((
                    node,
                    crate::text::GeometryRange {
                        bytes,
                        vertical: self.vertical_text(node),
                    },
                ))
            })
            .collect();
        frame
            .range_geometry(selected)
            .into_iter()
            .filter_map(|(node, rects)| {
                let plane = self.placement(node)?.children.plane();
                let rects = rects
                    .into_iter()
                    .filter_map(|rect| {
                        let quad = self.project(
                            &plane,
                            [rect.x, rect.y, rect.x + rect.width, rect.y + rect.height],
                        )?;
                        let left = quad.iter().map(|p| p[0]).min_by(f32::total_cmp)?;
                        let right = quad.iter().map(|p| p[0]).max_by(f32::total_cmp)?;
                        let top = quad.iter().map(|p| p[1]).min_by(f32::total_cmp)?;
                        let bottom = quad.iter().map(|p| p[1]).max_by(f32::total_cmp)?;
                        Some([left, top, right - left, bottom - top])
                    })
                    .collect();
                Some((node, rects))
            })
            .collect()
    }
    fn display_offsets(
        &self,
        node: D::NodeId,
        frame: &crate::text::TextFrame<D::NodeId>,
    ) -> Option<crate::text::DisplayOffsets> {
        let style = self.text_style(node)?;
        let text = self.dom.text(node)?;
        frame.display_offsets(node, text, style)
    }

    fn text_style(&self, node: D::NodeId) -> Option<&livery::ComputedValues> {
        self.styles.get(node).or_else(|| {
            let mut parent = flat_parent(self.dom, node);
            while let Some(id) = parent {
                if let Some(style) = self.styles.get(id) {
                    return Some(style);
                }
                parent = flat_parent(self.dom, id);
            }
            None
        })
    }

    fn vertical_text(&self, node: D::NodeId) -> bool {
        self.text_style(node)
            .is_some_and(|style| style.writing_mode.is_vertical())
    }

    fn placement(&self, node: D::NodeId) -> Option<placement::EnteredPlacement> {
        placement::node_placement(
            self.dom,
            self.styles,
            self.layout,
            self.element_scroll,
            node,
        )
    }

    fn project(&self, plane: &PlaneTransform, rect: [f32; 4]) -> Option<AuthoringQuad> {
        self.to_viewport(placement::project_quad(plane, rect))
    }

    fn to_viewport(&self, quad: Option<AuthoringQuad>) -> Option<AuthoringQuad> {
        Some(quad?.map(|[x, y]| [x - self.scroll.0, y - self.scroll.1]))
    }
}

fn inset([left, top, right, bottom]: [f32; 4], [t, r, b, l]: [f32; 4]) -> [f32; 4] {
    [left + l, top + t, right - r, bottom - b]
}
