use std::hash::Hash;

use buckram::{
    AnonymousBoxKind, BoxId, BoxOrigin, DisplayInside, Fragment, FragmentId, IdMap,
    InternalTableRole,
};
use livery::{ComputedValues, values::Matrix3D};
use paint_list_api::PlaneTransform;

use crate::{
    LiveryLayout, StylePlane, paint,
    placement::{project_quad, spec_matrix},
    transform_context::TransformContextFacts,
};

pub(super) struct Projection<'a, Id> {
    layout: &'a LiveryLayout<Id>,
    styles: &'a StylePlane<Id>,
    scroller: Option<BoxId>,
    boxes: IdMap<FragmentId, Option<usize>>,
    matrices: Vec<Matrix3D>,
    active: bool,
}

impl<'a, Id: Copy + Eq + Hash> Projection<'a, Id> {
    pub(super) fn new(
        layout: &'a LiveryLayout<Id>,
        styles: &'a StylePlane<Id>,
        scroller: Option<BoxId>,
    ) -> Self {
        Self {
            layout,
            styles,
            scroller,
            boxes: IdMap::default(),
            matrices: Vec::new(),
            active: styles.has_projected_scroll_overflow(),
        }
    }

    pub(super) fn rect(&mut self, part: &Fragment, rect: [f32; 4]) -> Option<[f32; 4]> {
        if !self.active {
            return None;
        }
        let index = self.matrix_of(part.id())?;
        let plane = PlaneTransform {
            m: self.matrices[index].0,
        };
        let quad = project_quad(&plane, rect);
        if let Some(quad) = quad {
            return Some(quad.iter().fold(
                [
                    f32::INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::NEG_INFINITY,
                ],
                |[left, top, right, bottom], &[x, y]| {
                    [left.min(x), top.min(y), right.max(x), bottom.max(y)]
                },
            ));
        }
        let (width, height) = self.layout.viewport;
        plane.projected_bounds(rect, [0.0, 0.0, width, height])
    }

    fn matrix_of(&mut self, id: FragmentId) -> Option<usize> {
        let fragments = self.layout.fragments();
        let mut outer = None;
        let mut cursor = Some(id);
        let mut above = Vec::new();
        while let Some(id) = cursor {
            if let Some(&matrix) = self.boxes.get(&id) {
                outer = matrix;
                break;
            }
            let part = fragments.get(id)?;
            if self.scroller == Some(part.box_id()) {
                break;
            }
            above.push(id);
            cursor = part.parent();
        }
        for id in above.into_iter().rev() {
            let part = fragments.get(id)?;
            let local = self.local_matrix(part);
            if let Some(local) = local {
                let matrix = outer.map_or(local, |parent| self.matrices[parent].multiply(&local));
                outer = Some(self.matrices.len());
                self.matrices.push(matrix);
            }
            self.boxes.insert(id, outer);
        }
        outer
    }

    fn local_matrix(&self, part: &Fragment) -> Option<Matrix3D> {
        let fragments = self.layout.fragments();
        let (style, context) = self.style(part)?;
        let parent = std::iter::successors(part.parent(), |&id| fragments.get(id)?.parent())
            .filter_map(|id| fragments.get(id))
            .find_map(|parent| {
                let (style, context) = self.style(parent)?;
                Some((style, parent, context))
            });
        Some(spec_matrix(&paint::transform_spec(
            style, part, parent, context,
        )?))
    }

    fn style(&self, part: &Fragment) -> Option<(&ComputedValues, TransformContextFacts)> {
        let boxes = self.layout.boxes();
        let css_box = &boxes[part.box_id()];
        if css_box.display.internal_table == Some(InternalTableRole::Grid) {
            return None;
        }
        let style = match css_box.origin {
            BoxOrigin::Anonymous {
                owner: Some(node),
                kind: AnonymousBoxKind::TableWrapper,
            } => self.styles.get(node),
            _ => self.styles.of_box(css_box),
        }?;
        let is_item = css_box.parent().is_some_and(|parent| {
            matches!(
                boxes[parent].display.inside,
                Some(DisplayInside::Flex | DisplayInside::Grid)
            )
        });
        Some((
            style,
            TransformContextFacts::for_box(style, css_box.replaced, is_item),
        ))
    }
}
