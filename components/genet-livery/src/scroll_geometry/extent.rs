use std::hash::Hash;

use buckram::{
    AnonymousBoxKind, BoxGeneration, BoxId, BoxOrigin, ContainingBlock, CssBox, DisplayInside,
    DisplayOutside, DisplayRole, InternalTableRole, PositioningScheme,
};
use livery::values::Overflow;

use crate::{LiveryLayout, StylePlane, layout::used_values};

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
    x: f32,
    y: f32,
}

impl End {
    fn include(&mut self, reach: Reach, x: f32, y: f32) {
        if reach.x {
            self.x = self.x.max(x);
        }
        if reach.y {
            self.y = self.y.max(y);
        }
    }

    fn include_padded(&mut self, scroller: Scroller, x: f32, y: f32) {
        let (right, bottom) = scroller.end_padding;
        self.include(Reach::FULL, x + right, y + bottom);
    }
}

impl<Id: Copy + Eq + Hash> ScrollableContent<'_, Id> {
    pub fn end(&self, start: (f32, f32)) -> (f32, f32) {
        let mut end = End {
            x: start.0,
            y: start.1,
        };
        let boxes = self.fragments.boxes();
        let own = match self.scroller {
            Some(scroller) => boxes[scroller.box_id].children(),
            None => boxes.roots(),
        };
        if let Some(scroller) = self.scroller {
            for &child in own {
                self.include_in_flow(child, scroller, &mut end);
            }
            if let Some((right, bottom)) = self.lines_of(&boxes[scroller.box_id]) {
                end.include_padded(scroller, right, bottom);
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
            for part in self.fragments.fragments().fragments_for_box(id) {
                if !is_text || (part.width > 0.0 && part.height > 0.0) {
                    end.include(reach, part.x + part.width, part.y + part.height);
                }
            }
            let Some(reach) = self.passes(css_box).within(reach) else {
                continue;
            };
            if let Some((right, bottom)) = self.lines_of(css_box) {
                end.include(reach, right, bottom);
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
        let [_, right, bottom, _] = used.as_ref().map_or([0.0; 4], |used| used.margins);
        let (right, bottom) = scroller.end_margins(right, bottom);
        let [top, _, _, left] = used
            .filter(|_| css_box.positioning == PositioningScheme::Relative)
            .map_or([0.0; 4], |used| used.insets.map(Option::unwrap_or_default));
        for part in self.fragments.fragments().fragments_for_box(id) {
            end.include_padded(
                scroller,
                part.x - left + (part.width + right).max(0.0),
                part.y - top + (part.height + bottom).max(0.0),
            );
        }
    }

    fn lines_of(&self, css_box: &CssBox<Id>) -> Option<(f32, f32)> {
        let BoxOrigin::Element(node) = css_box.origin else {
            return None;
        };
        let lines = self.fragments.inline_scroll_bounds(node)?;
        Some((lines.x + lines.width, lines.y + lines.height))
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
