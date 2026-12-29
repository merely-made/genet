use std::{collections::HashMap, hash::Hash, sync::Arc};

use buckram::{ContainingBlock, CssBox, PositioningScheme};
use layout_dom_api::{LayoutDom, NodeKind, flat_parent};
use livery::values::{Display, Matrix3D, Visibility};
use paint_list_api::{
    BorderRadius, ClipKind, ClipSpec, DeviceIntSize, LayoutPoint, LayoutRect, PathCommand,
    PlaneTransform, TransformSpec,
};

use crate::{LiveryLayout, StylePlane, layout::content_box_rect, paint};

#[derive(Clone, Debug)]
pub struct ElementGeometry {
    pub content_rect: (f32, f32, f32, f32),
    border_rect: (f32, f32, f32, f32),
    continued_borders: Vec<(f32, f32, f32, f32)>,
    corners: Vec<BorderRadius>,
    plane: PlaneTransform,
    viewport: [f32; 4],
    clips: Vec<GeometryClip>,
    border_clip_count: usize,
}

pub(crate) fn unproject(plane: &PlaneTransform, point: [f32; 2]) -> Option<[f32; 2]> {
    let m = &plane.m;
    if m[1] != 0.0 || m[4] != 0.0 || m[3] != 0.0 || m[7] != 0.0 || m[15] != 1.0 {
        return plane.unproject_point(point);
    }
    let [sx, sy] = [m[0], m[5]];
    if sx == 0.0 || sy == 0.0 || !sx.is_finite() || !sy.is_finite() {
        return None;
    }
    let local = [
        ((f64::from(point[0]) - f64::from(m[12])) / f64::from(sx)) as f32,
        ((f64::from(point[1]) - f64::from(m[13])) / f64::from(sy)) as f32,
    ];
    local.iter().all(|v| v.is_finite()).then_some(local)
}

impl ElementGeometry {
    pub fn content_size(&self) -> (f32, f32) {
        (self.content_rect.2, self.content_rect.3)
    }

    pub fn border_rect(&self) -> (f32, f32, f32, f32) {
        self.border_rect
    }

    pub fn border_bounds(&self) -> Option<[f32; 4]> {
        let mut min = (f32::INFINITY, f32::INFINITY);
        let mut max = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (x, y, w, h) in self.border_pieces() {
            if let Some(quad) = self.project_box([x, y, x + w, y + h]) {
                for [px, py] in quad {
                    min = (min.0.min(px), min.1.min(py));
                    max = (max.0.max(px), max.1.max(py));
                }
            } else if let Some([left, top, right, bottom]) = self
                .plane
                .projected_bounds([x, y, x + w, y + h], self.viewport)
            {
                min = (min.0.min(left), min.1.min(top));
                max = (max.0.max(right), max.1.max(bottom));
            }
        }
        min.0.is_finite().then_some([min.0, min.1, max.0 - min.0, max.1 - min.1])
    }

    pub(crate) fn project_box(&self, rect: [f32; 4]) -> Option<[[f32; 2]; 4]> {
        project_quad(&self.plane, rect)
    }

    pub(crate) fn border_corner(&self) -> Option<[f32; 2]> {
        let (x, y, width, height) = self.border_rect;
        self.project_box([x, y, x + width, y + height])
            .map(|corners| corners[0])
    }

    pub fn border_size(&self) -> (f32, f32) {
        (self.border_rect.2, self.border_rect.3)
    }

    pub fn map_to_local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let [x, y] = unproject(&self.plane, [x, y])?;
        Some((x - self.content_rect.0, y - self.content_rect.1))
    }

    pub fn map_to_border_local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let [x, y] = unproject(&self.plane, [x, y])?;
        Some((x - self.border_rect.0, y - self.border_rect.1))
    }

    pub fn map_to_content(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        if !self.clips.iter().all(|clip| clip.contains(x, y)) {
            return None;
        }
        let local = self.map_to_local(x, y)?;
        contains((0.0, 0.0, self.content_rect.2, self.content_rect.3), local).then_some(local)
    }

    fn border_pieces(&self) -> impl Iterator<Item = (f32, f32, f32, f32)> + '_ {
        std::iter::once(self.border_rect).chain(self.continued_borders.iter().copied())
    }

    pub(crate) fn hits_border(&self, x: f32, y: f32) -> bool {
        self.clips[..self.border_clip_count]
            .iter()
            .all(|clip| clip.contains(x, y))
            && unproject(&self.plane, [x, y]).is_some_and(|[x, y]| {
                self.border_pieces()
                    .enumerate()
                    .any(|(piece, (left, top, w, h))| {
                        let area = LayoutRect::new(
                            LayoutPoint::new(left, top),
                            LayoutPoint::new(left + w, top + h),
                        );
                        border_axis_contains(w, x - left)
                            && border_axis_contains(h, y - top)
                            && self.corners.get(piece).is_none_or(|radius| {
                                paint::holds(area, radius, LayoutPoint::new(x, y))
                            })
                    })
            })
    }
}

fn border_axis_contains(extent: f32, offset: f32) -> bool {
    if extent == 0.0 {
        offset == 0.0
    } else {
        extent > 0.0 && offset >= 0.0 && offset < extent
    }
}

pub fn element_geometry<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    node: D::NodeId,
) -> Option<ElementGeometry>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    node_placement(dom, styles, fragments, scroll_offsets, node)?.geometry
}

pub(crate) fn node_placement<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    node: D::NodeId,
) -> Option<EnteredPlacement>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !dom.is_live(node) {
        return None;
    }
    let mut ancestors = Vec::new();
    let mut current = Some(node);
    while let Some(id) = current {
        ancestors.push(id);
        if styles.in_top_layer(id) {
            break;
        }
        current =
            paint::generated_parent_node(styles, fragments, id).or_else(|| flat_parent(dom, id));
    }
    let mut placement = PlacementState::default();
    for id in ancestors.into_iter().rev() {
        let entered = placement.enter(dom, styles, fragments, scroll_offsets, id)?;
        if id == node {
            return Some(entered);
        }
        placement = entered.children;
    }
    None
}

#[derive(Clone, Debug)]
struct GeometryClip {
    plane: PlaneTransform,
    clip: ClipSpec,
}

impl GeometryClip {
    fn contains(&self, x: f32, y: f32) -> bool {
        let Some([x, y]) = unproject(&self.plane, [x, y]) else {
            return false;
        };
        match &self.clip.kind {
            ClipKind::Rect(rect) => contains(
                (rect.min.x, rect.min.y, rect.width(), rect.height()),
                (x, y),
            ),
            ClipKind::RoundedRect { rect, radius, .. } => {
                contains(
                    (rect.min.x, rect.min.y, rect.width(), rect.height()),
                    (x, y),
                ) && paint::holds(*rect, radius, LayoutPoint::new(x, y))
            },
            ClipKind::Path(path) => {
                let points = path
                    .commands
                    .iter()
                    .filter_map(|command| match command {
                        PathCommand::MoveTo(point) | PathCommand::LineTo(point) => {
                            Some((point.x, point.y))
                        },
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                point_in_polygon(&points, x, y)
            },
        }
    }
}

#[derive(Clone, Debug)]
struct Surroundings {
    matrix: Matrix3D,
    clips: Vec<GeometryClip>,
}

#[derive(Clone)]
pub(crate) struct PlacementState {
    matrix: Matrix3D,
    clips: Vec<GeometryClip>,
    absolute: Option<Arc<Surroundings>>,
    fixed: Option<Arc<Surroundings>>,
}

impl Default for PlacementState {
    fn default() -> Self {
        Self {
            matrix: Matrix3D::IDENTITY,
            clips: Vec::new(),
            absolute: None,
            fixed: None,
        }
    }
}

pub(crate) struct EnteredPlacement {
    pub geometry: Option<ElementGeometry>,
    pub children: PlacementState,
}

impl PlacementState {
    pub(crate) fn around<Id>(&self, css_box: &CssBox<Id>, page_scroll: (f32, f32)) -> Self {
        let (holder, scroll) = match css_box.positioning {
            PositioningScheme::Absolute => (&self.absolute, (0.0, 0.0)),
            PositioningScheme::Fixed => (&self.fixed, page_scroll),
            _ => return self.clone(),
        };
        if css_box.containing_block == ContainingBlock::Initial {
            return Self {
                matrix: Matrix3D::translation(scroll.0, scroll.1, 0.0),
                ..Self::default()
            };
        }
        let mut around = self.clone();
        if let Some(holder) = holder {
            around.matrix = holder.matrix;
            around.clips.clone_from(&holder.clips);
        }
        around
    }

    fn hold<Id>(&mut self, css_box: &CssBox<Id>) {
        let holds = css_box.containing_block_establishment;
        if !holds.absolute && !holds.fixed {
            return;
        }
        let content = Arc::new(Surroundings {
            matrix: self.matrix,
            clips: self.clips.clone(),
        });
        if holds.fixed {
            self.fixed = Some(Arc::clone(&content));
        }
        if holds.absolute {
            self.absolute = Some(content);
        }
    }

    pub(crate) fn plane(&self) -> PlaneTransform {
        PlaneTransform { m: self.matrix.0 }
    }

    pub(crate) fn shows(&self, x: f32, y: f32) -> bool {
        self.clips.iter().all(|clip| clip.contains(x, y))
    }

    pub(crate) fn hits_pseudo(
        &self,
        style: &livery::ComputedValues,
        fragment: &buckram::Fragment,
        x: f32,
        y: f32,
    ) -> bool {
        if !self.clips.iter().all(|clip| clip.contains(x, y)) {
            return false;
        }
        let context = crate::transform_context::TransformContextFacts::for_box(style, false, false);
        let matrix = paint::transform_spec(style, fragment, None, context)
            .map_or(self.matrix, |transform| {
                self.matrix.multiply(&spec_matrix(&transform))
            });
        let plane = PlaneTransform { m: matrix.0 };
        if let Some(clip) = paint::polygon_clip(style, fragment)
            && !(GeometryClip { plane, clip }).contains(x, y)
        {
            return false;
        }
        unproject(&plane, [x, y]).is_some_and(|[x, y]| {
            contains(
                (fragment.x, fragment.y, fragment.width, fragment.height),
                (x, y),
            ) && paint::holds(
                paint::bounds(fragment),
                &paint::border_radius(style, fragment),
                LayoutPoint::new(x, y),
            )
        })
    }

    pub(crate) fn enter<D>(
        &self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
        scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
        id: D::NodeId,
    ) -> Option<EnteredPlacement>
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        let css_box = fragments.outer_box(id);
        let mut next = css_box.map_or_else(
            || self.clone(),
            |css_box| self.around(css_box, fragments.page_scroll()),
        );
        let mut geometry = None;
        if dom.kind(id) == NodeKind::Element {
            let style = styles.get(id)?;
            if style.display == Display::None || style.visibility != Visibility::Visible
                || paint::culled_by_backface(dom, styles, fragments, id)
            {
                return None;
            }
            let mut pieces = fragments.outer_box_fragments(id);
            if let Some(fragment) = pieces.next() {
                let parent = paint::transform_parent(dom, styles, fragments, id);
                let context = paint::transform_context_for_node(dom, styles, fragments, id)?;
                if let Some(transform) = paint::transform_spec(style, fragment, parent, context) {
                    next.matrix = next.matrix.multiply(&spec_matrix(&transform));
                }
                let plane = PlaneTransform { m: next.matrix.0 };
                if let Some(clip) = paint::polygon_clip(style, fragment) {
                    next.clips.push(GeometryClip { plane, clip });
                }
                let border_clip_count = next.clips.len();
                let paints_as_inline = paint::paints_as_inline_box(fragments, id, style);
                if !paints_as_inline {
                    let viewport = DeviceIntSize::new(
                        fragments.viewport.0 as i32,
                        fragments.viewport.1 as i32,
                    );
                    if let Some(clip) = paint::descendant_clip(style, fragment, viewport) {
                        next.clips.push(GeometryClip { plane, clip });
                    }
                }
                let mut corners = Vec::new();
                let first = paint::border_radius(style, fragment);
                if !first.is_zero() {
                    corners.push(first);
                }
                geometry = Some(ElementGeometry {
                    content_rect: content_box_rect(style, fragment),
                    border_rect: (fragment.x, fragment.y, fragment.width, fragment.height),
                    continued_borders: pieces
                        .map(|part| {
                            if !corners.is_empty() {
                                corners.push(paint::border_radius(style, part));
                            }
                            (part.x, part.y, part.width, part.height)
                        })
                        .collect(),
                    corners,
                    plane,
                    viewport: [0.0, 0.0, fragments.viewport.0, fragments.viewport.1],
                    clips: next.clips.clone(),
                    border_clip_count,
                });
            }
        }
        if let Some(&(x, y)) = scroll_offsets.get(&id) {
            next.matrix = next
                .matrix
                .multiply(&Matrix3D::translation(-x, -y, 0.0));
        }
        if let Some(css_box) = css_box {
            next.hold(css_box);
        }
        Some(EnteredPlacement {
            geometry,
            children: next,
        })
    }
}

pub(crate) fn spec_matrix(spec: &TransformSpec) -> Matrix3D {
    let matrix = &spec.transform;
    Matrix3D([
        matrix.m11, matrix.m12, matrix.m13, matrix.m14,
        matrix.m21, matrix.m22, matrix.m23, matrix.m24,
        matrix.m31, matrix.m32, matrix.m33, matrix.m34,
        matrix.m41 + spec.origin.x, matrix.m42 + spec.origin.y, matrix.m43, matrix.m44,
    ])
}

pub(crate) fn flat_parent_element<D: LayoutDom>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
    std::iter::successors(flat_parent(dom, node), |id| flat_parent(dom, *id))
        .find(|id| dom.kind(*id) == NodeKind::Element)
}

pub(crate) fn project_quad(plane: &PlaneTransform, [x0, y0, x1, y1]: [f32; 4]) -> Option<[[f32; 2]; 4]> {
    Some([
        plane.project_point([x0, y0])?,
        plane.project_point([x1, y0])?,
        plane.project_point([x1, y1])?,
        plane.project_point([x0, y1])?,
    ])
}

fn contains(rect: (f32, f32, f32, f32), point: (f32, f32)) -> bool {
    rect.2 > 0.0
        && rect.3 > 0.0
        && point.0 >= rect.0
        && point.1 >= rect.1
        && point.0 < rect.0 + rect.2
        && point.1 < rect.1 + rect.3
}

fn point_in_polygon(points: &[(f32, f32)], x: f32, y: f32) -> bool {
    let Some(&last) = points.last() else {
        return false;
    };
    let mut previous = last;
    let mut winding = 0_i32;
    for &(cx, cy) in points {
        let (px, py) = previous;
        let side = (cx - px) * (y - py) - (x - px) * (cy - py);
        if side.abs() <= f32::EPSILON
            && x >= px.min(cx)
            && x <= px.max(cx)
            && y >= py.min(cy)
            && y <= py.max(cy)
        {
            return true;
        }
        if py <= y {
            if cy > y && side > 0.0 {
                winding += 1;
            }
        } else if cy <= y && side < 0.0 {
            winding -= 1;
        }
        previous = (cx, cy);
    }
    winding != 0
}

#[test]
fn inverse_scale_preserves_exact_edges_and_rejects_singular_planes() {
    let mut plane = PlaneTransform {
        m: [1.25, 0., 0., 0., 0., -1.25, 0., 0., 0., 0., 1., 0., 50., 30., 0., 1.],
    };
    assert_eq!(unproject(&plane, [60., 40.]), Some([8., -8.]));
    let adjacent = [60.0_f32.next_up(), 40.];
    assert!(unproject(&plane, adjacent).unwrap()[0] > 8.);
    plane.m[0] = 0.;
    assert_eq!(unproject(&plane, [60., 40.]), None);
    plane.m[0] = f32::INFINITY;
    assert_eq!(unproject(&plane, [60., 40.]), None);
    plane.m[0] = 1.;
    plane.m[3] = 0.001;
    assert_eq!(unproject(&plane, adjacent), plane.unproject_point(adjacent));
}
