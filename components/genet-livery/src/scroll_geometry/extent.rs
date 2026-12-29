use std::hash::Hash;

use buckram::{
    AnonymousBoxKind, BoxGeneration, BoxId, BoxOrigin, ContainingBlock, CssBox, DisplayInside,
    DisplayOutside, DisplayRole, FlowAxes, InternalTableRole, PhysicalSide, PositioningScheme,
};
use livery::{ComputedValues, values::Overflow};

use super::projection::Projection;
use crate::{
    LiveryLayout, StylePlane,
    layout::{flex_axes::FlexAxes, used_values},
};

pub(super) struct ScrollableContent<'a, Id> {
    pub styles: &'a StylePlane<Id>,
    pub fragments: &'a LiveryLayout<Id>,
    pub scroller: Option<Scroller>,
}

#[derive(Clone, Copy)]
pub(super) struct Scroller {
    pub box_id: BoxId,
    pub end_padding: (f32, f32),
    pub scrolls: (bool, bool),
}

#[derive(Clone, Copy)]
pub(super) struct ScrollAxes {
    leftward: bool,
    upward: bool,
}

impl ScrollAxes {
    pub(super) fn new(flow: FlowAxes) -> Self {
        Self::from_starts([flow.inline_start(), flow.block_start()])
    }

    pub(super) fn of(style: &ComputedValues, flow: FlowAxes) -> Self {
        if style.display.is_flex() {
            Self::from_starts(FlexAxes::of(style, flow).scroll_starts())
        } else {
            Self::new(flow)
        }
    }

    fn from_starts(starts: [PhysicalSide; 2]) -> Self {
        Self {
            leftward: starts.contains(&PhysicalSide::Right),
            upward: starts.contains(&PhysicalSide::Bottom),
        }
    }

    pub(super) fn origin(self, start: (f32, f32), span: (f32, f32)) -> (f32, f32) {
        (
            if self.leftward {
                start.0 + span.0
            } else {
                start.0
            },
            if self.upward {
                start.1 + span.1
            } else {
                start.1
            },
        )
    }

    pub(super) fn distance(self, origin: (f32, f32), end: (f32, f32)) -> (f32, f32) {
        (
            if self.leftward {
                origin.0 - end.0
            } else {
                end.0 - origin.0
            },
            if self.upward {
                origin.1 - end.1
            } else {
                end.1 - origin.1
            },
        )
    }

    pub(super) fn clamp(self, (x, y): (f32, f32), (max_x, max_y): (f32, f32)) -> (f32, f32) {
        let on = |value: f32, max: f32, reversed| {
            if reversed {
                value.clamp(-max, 0.0)
            } else {
                value.clamp(0.0, max)
            }
        };
        (on(x, max_x, self.leftward), on(y, max_y, self.upward))
    }

    pub(super) fn ends(self, [top, right, bottom, left]: [f32; 4]) -> (f32, f32) {
        (
            if self.leftward { left } else { right },
            if self.upward { top } else { bottom },
        )
    }

    fn of_rect(self, [left, top, right, bottom]: [f32; 4]) -> (f32, f32) {
        (
            if self.leftward { left } else { right },
            if self.upward { top } else { bottom },
        )
    }

    fn extend(self, (x, y): (f32, f32), (inline, block): (f32, f32)) -> (f32, f32) {
        (
            if self.leftward {
                x - inline
            } else {
                x + inline
            },
            if self.upward { y - block } else { y + block },
        )
    }
}

impl Scroller {
    fn end_margins(self, right: f32, bottom: f32) -> (f32, f32) {
        let counted = |scrolls, margin: f32| if scrolls { margin } else { margin.min(0.0) };
        (
            counted(self.scrolls.0, right),
            counted(self.scrolls.1, bottom),
        )
    }
}

#[derive(Clone, Copy)]
struct Reach {
    x: bool,
    y: bool,
}

impl Reach {
    const FULL: Self = Self { x: true, y: true };

    fn within(self, outer: Self) -> Option<Self> {
        let both = Self {
            x: self.x && outer.x,
            y: self.y && outer.y,
        };
        (both.x || both.y).then_some(both)
    }
}

#[derive(Clone, Copy)]
struct End {
    axes: ScrollAxes,
    origin: (f32, f32),
    x: f32,
    y: f32,
}

impl End {
    fn include(&mut self, reach: Reach, x: f32, y: f32) {
        if reach.x {
            self.x = if self.axes.leftward {
                self.x.min(x)
            } else {
                self.x.max(x)
            };
        }
        if reach.y {
            self.y = if self.axes.upward {
                self.y.min(y)
            } else {
                self.y.max(y)
            };
        }
    }

    fn include_rect(&mut self, reach: Reach, rect: [f32; 4]) {
        let (x, y) = self.axes.of_rect(rect);
        self.include(reach, x, y);
    }

    fn include_projected(&mut self, reach: Reach, rect: [f32; 4]) {
        let distance = self.axes.distance(self.origin, self.axes.of_rect(rect));
        if distance.0 >= 0.0 && distance.1 >= 0.0 {
            self.include_rect(reach, rect);
        }
    }

    fn include_padded(&mut self, scroller: Scroller, end: (f32, f32)) {
        let (x, y) = self.axes.extend(end, scroller.end_padding);
        self.include(Reach::FULL, x, y);
    }
}

impl<Id: Copy + Eq + Hash> ScrollableContent<'_, Id> {
    pub fn end(&self, start: (f32, f32), axes: ScrollAxes) -> (f32, f32) {
        let mut end = End {
            axes,
            origin: start,
            x: start.0,
            y: start.1,
        };
        let mut projection =
            Projection::new(self.fragments, self.styles, self.scroller.map(|s| s.box_id));
        let boxes = self.fragments.boxes();
        let own = match self.scroller {
            Some(scroller) => boxes[scroller.box_id].children(),
            None => boxes.roots(),
        };
        if let Some(scroller) = self.scroller {
            for &child in own {
                self.include_in_flow(child, scroller, &mut end);
            }
            if let Some(rect) = self.lines_of(&boxes[scroller.box_id]) {
                end.include_padded(scroller, axes.of_rect(rect));
            }
        }
        let mut open: Vec<_> = own.iter().map(|&child| (child, Reach::FULL)).collect();
        open.extend(self.boxes_that_leave_a_trap());
        while let Some((id, mut reach)) = open.pop() {
            let css_box = &boxes[id];
            if !css_box.positioning.is_in_flow() {
                let Some(found) = self.reach_of(id) else {
                    continue;
                };
                reach = found;
            }
            let is_text = matches!(css_box.origin, BoxOrigin::Text(_));
            let parts = || self.fragments.fragments().fragments_for_box(id);
            for part in parts() {
                if !is_text || (part.width > 0.0 && part.height > 0.0) {
                    let rect = [part.x, part.y, part.x + part.width, part.y + part.height];
                    let projected = projection.rect(part, rect);
                    if self.scroller.is_some() || projected.is_none() {
                        end.include_rect(reach, rect);
                    }
                    if let Some(projected) = projected {
                        end.include_projected(reach, projected);
                    }
                }
            }
            let Some(reach) = self.passes(css_box).within(reach) else {
                continue;
            };
            if let Some(rect) = self.lines_of(css_box) {
                let projected = parts().next().and_then(|part| projection.rect(part, rect));
                if self.scroller.is_some() || projected.is_none() {
                    end.include_rect(reach, rect);
                }
                if let Some(projected) = projected {
                    end.include_projected(reach, projected);
                }
            }
            open.extend(css_box.children().iter().map(|&child| (child, reach)));
        }
        (end.x, end.y)
    }

    fn include_in_flow(&self, id: BoxId, scroller: Scroller, end: &mut End) {
        let css_box = &self.fragments.boxes()[id];
        let is_in_a_line = matches!(css_box.origin, BoxOrigin::Text(_))
            || css_box.display.outside == Some(DisplayOutside::Inline);
        if is_in_a_line || !css_box.positioning.is_in_flow() {
            return;
        }
        let used = match css_box.origin {
            BoxOrigin::Element(node)
            | BoxOrigin::Anonymous {
                owner: Some(node),
                kind: AnonymousBoxKind::TableWrapper,
            } => used_values(self.styles, self.fragments, node),
            _ => None,
        };
        let margins = used.as_ref().map_or([0.0; 4], |used| used.margins);
        let (x_margin, y_margin) = end.axes.ends(margins);
        let (x_margin, y_margin) = scroller.end_margins(x_margin, y_margin);
        let [top, _, _, left] = used
            .filter(|_| css_box.positioning == PositioningScheme::Relative)
            .map_or([0.0; 4], |used| used.insets.map(Option::unwrap_or_default));
        for part in self.fragments.fragments().fragments_for_box(id) {
            let (x, y) = (part.x - left, part.y - top);
            let border = end.axes.of_rect([x, y, x + part.width, y + part.height]);
            let margin = (
                (part.width + x_margin).max(0.0) - part.width,
                (part.height + y_margin).max(0.0) - part.height,
            );
            end.include_padded(scroller, end.axes.extend(border, margin));
        }
    }

    fn lines_of(&self, css_box: &CssBox<Id>) -> Option<[f32; 4]> {
        let BoxOrigin::Element(node) = css_box.origin else {
            return None;
        };
        let lines = self.fragments.inline_scroll_bounds(node)?;
        Some([
            lines.x,
            lines.y,
            lines.x + lines.width,
            lines.y + lines.height,
        ])
    }

    fn passes(&self, css_box: &CssBox<Id>) -> Reach {
        let Some(style) = self.styles.of_box(css_box) else {
            return Reach::FULL;
        };
        let contain = crate::box_tree::used_containment(style, css_box.replaced);
        let contained = (contain.has_layout() || contain.has_paint())
            && takes_layout_containment(&css_box.display);
        Reach {
            x: !contained && style.overflow_x == Overflow::Visible,
            y: !contained && style.overflow_y == Overflow::Visible,
        }
    }

    fn reach_of(&self, mut id: BoxId) -> Option<Reach> {
        let boxes = self.fragments.boxes();
        let mut reach = Reach::FULL;
        loop {
            match boxes[id].containing_block {
                ContainingBlock::Box(outer)
                    if self
                        .scroller
                        .is_some_and(|scroller| scroller.box_id == outer) =>
                {
                    return Some(reach);
                },
                ContainingBlock::Box(outer) => {
                    reach = self.passes(&boxes[outer]).within(reach)?;
                    id = outer;
                },
                ContainingBlock::Initial => {
                    let scrolls = self.scroller.is_none()
                        && boxes[id].positioning != PositioningScheme::Fixed;
                    return scrolls.then_some(reach);
                },
            }
        }
    }

    fn boxes_that_leave_a_trap(&self) -> impl Iterator<Item = (BoxId, Reach)> {
        let boxes = self.fragments.boxes();
        boxes
            .iter()
            .filter(|(_, css_box)| !css_box.positioning.is_in_flow())
            .filter(|(_, css_box)| {
                std::iter::successors(css_box.parent(), |id| boxes[*id].parent())
                    .take_while(|id| css_box.containing_block != ContainingBlock::Box(*id))
                    .any(|id| {
                        let passes = self.passes(&boxes[id]);
                        !passes.x || !passes.y
                    })
            })
            .map(|(id, _)| (id, Reach::FULL))
    }
}

fn takes_layout_containment(display: &DisplayRole) -> bool {
    display.generation == BoxGeneration::Normal
        && matches!(
            display.internal_table,
            None | Some(
                InternalTableRole::Wrapper
                    | InternalTableRole::Grid
                    | InternalTableRole::Cell
                    | InternalTableRole::Caption
            )
        )
        && (display.outside, display.inside)
            != (Some(DisplayOutside::Inline), Some(DisplayInside::Flow))
}
