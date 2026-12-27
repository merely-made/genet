use buckram::InternalTableRole;
use livery::values::{AutoColor, OutlineOffset, OutlineStyle};

use super::*;

/// How wide `outline-style: auto` is drawn, whatever its width says.
const AUTO_WIDTH: f32 = 2.0;

impl PaintBuilder<'_> {
    /// Outlines lie over the content around them, so they wait until the content of their layer
    /// is drawn. This draws them, parents before children, and leaves the first `kept` waiting.
    pub(super) fn draw_outlines(&mut self, kept: usize) {
        if self.outlines.len() > kept {
            let waiting = self.outlines.split_off(kept);
            self.commands.edit().extend(waiting);
        }
    }

    /// Lets the outline of an element wait: one closed ring around each of its boxes.
    pub(super) fn add_outline<Id: Copy + Eq + Hash>(
        &mut self,
        frame: &TextFrame<Id>,
        fragments: &LiveryLayout<Id>,
        id: Id,
        style: &ComputedValues,
        inline: bool,
    ) {
        let Some(line) = Line::of(style) else {
            return;
        };
        let boxes = fragments.boxes();
        let role = boxes
            .principal_box(id)
            .and_then(|box_id| boxes[box_id].display.internal_table);
        if matches!(
            role,
            Some(InternalTableRole::Column | InternalTableRole::ColumnGroup)
        ) {
            return;
        }
        let pixels = self.pixels();
        let lines = frame
            .inline_fragments(id)
            .filter(|lines| inline && !lines.is_empty());
        if let Some(lines) = lines {
            for fragment in lines {
                line.around(style, &pixels.snapped(fragment), &mut self.outlines);
            }
        } else if inline || fragments.table_paint_manages_node(id) {
            if let Some(fragment) = fragments.get(id) {
                line.around(style, &pixels.snapped(fragment), &mut self.outlines);
            }
        } else {
            for fragment in box_pieces(fragments, id) {
                line.around(style, &pixels.snapped(fragment), &mut self.outlines);
            }
        }
    }

    pub(super) fn draw_outline(&mut self, style: &ComputedValues, fragment: &Fragment) {
        if let Some(line) = Line::of(style) {
            line.around(style, fragment, self.list.commands.edit());
        }
    }
}

pub(super) fn is_visible(style: &ComputedValues) -> bool {
    Line::of(style).is_some()
}

struct Line {
    style: OutlineStyle,
    width: f32,
    /// How far its outer edge lies outside the border edge.
    reach: f32,
    color: ColorF,
}

impl Line {
    fn of(style: &ComputedValues) -> Option<Self> {
        let em = used_font_size(style);
        let width = match style.outline_style {
            OutlineStyle::None => return None,
            OutlineStyle::Auto => AUTO_WIDTH,
            _ => crate::style::whole_line_width(border_width_px(
                CssBorderStyle::Solid,
                style.outline_width,
                em,
            )),
        };
        let AutoColor::Color(color) = &style.outline_color else {
            return None;
        };
        let color = resolve_color(color);
        let offset = match style.outline_offset {
            OutlineOffset::Inset => -width,
            OutlineOffset::Length(length) => length.unit.to_px(length.value, em, 16.0),
        };
        (width > 0.0 && color.a > 0.0).then_some(Self {
            style: style.outline_style,
            width,
            reach: offset + width,
            color,
        })
    }

    fn around(&self, style: &ComputedValues, fragment: &Fragment, out: &mut Vec<PaintCmd>) {
        let edge = bounds(fragment);
        // A negative offset shrinks each side only until the two lines meet.
        let grown = |from: f32, to: f32| {
            let (from, to) = (from - self.reach, to + self.reach);
            let missing = (2.0 * self.width - (to - from)).max(0.0) * 0.5;
            (from - missing, to + missing)
        };
        let (left, right) = grown(edge.min.x, edge.max.x);
        let (top, bottom) = grown(edge.min.y, edge.max.y);
        if ![left, right, top, bottom]
            .iter()
            .all(|side| side.is_finite())
        {
            return;
        }
        let whole = Ring {
            rect: LayoutRect::new(LayoutPoint::new(left, top), LayoutPoint::new(right, bottom)),
            radius: corners(border_radius(style, fragment), |radius| {
                // The inner edge follows the curve of the box, the outer one runs beside it.
                let inside = moved(radius, self.reach - self.width);
                if inside.width > 0.0 && inside.height > 0.0 {
                    inside + LayoutSize::splat(self.width)
                } else {
                    moved(radius, self.reach)
                }
            }),
            width: self.width,
        };
        let plain = [self.color; 4];
        let (dark, light) = (shaded(self.color, true), shaded(self.color, false));
        let (sunken, raised) = ([dark, light, light, dark], [light, dark, dark, light]);
        match self.style {
            OutlineStyle::Dotted | OutlineStyle::Dashed => {
                let pattern = if self.style == OutlineStyle::Dotted {
                    BorderStyle::Dotted
                } else {
                    BorderStyle::Dashed
                };
                // The renderers draw patterns only along circular corners.
                let radius = corners(whole.radius, |radius| {
                    LayoutSize::splat(radius.width.min(radius.height))
                });
                out.push(Ring { radius, ..whole }.drawn(pattern, plain));
            },
            OutlineStyle::Double if self.width >= 3.0 => {
                let line = (self.width / 3.0).round();
                out.push(whole.part(0.0, line).drawn(BorderStyle::Solid, plain));
                out.push(
                    whole
                        .part(self.width - line, line)
                        .drawn(BorderStyle::Solid, plain),
                );
            },
            OutlineStyle::Groove | OutlineStyle::Ridge => {
                let half = self.width * 0.5;
                let (outside, inside) = if self.style == OutlineStyle::Groove {
                    (sunken, raised)
                } else {
                    (raised, sunken)
                };
                out.push(whole.part(0.0, half).drawn(BorderStyle::Solid, outside));
                out.push(whole.part(half, half).drawn(BorderStyle::Solid, inside));
            },
            OutlineStyle::Inset => out.push(whole.drawn(BorderStyle::Solid, sunken)),
            OutlineStyle::Outset => out.push(whole.drawn(BorderStyle::Solid, raised)),
            _ => out.push(whole.drawn(BorderStyle::Solid, plain)),
        }
    }
}

#[derive(Clone, Copy)]
struct Ring {
    rect: LayoutRect,
    radius: BorderRadius,
    width: f32,
}

impl Ring {
    /// The part of this ring that starts `inside` its outer edge.
    fn part(&self, inside: f32, width: f32) -> Self {
        Self {
            rect: self.rect.inflate(-inside, -inside),
            radius: corners(self.radius, |radius| moved(radius, -inside)),
            width,
        }
    }

    /// The colors are those of the top, right, bottom and left side.
    fn drawn(&self, style: BorderStyle, [top, right, bottom, left]: [ColorF; 4]) -> PaintCmd {
        let side = |color| BorderSide { color, style };
        PaintCmd::DrawBorder(BorderItem {
            placement: CommonPlacement::new(self.rect),
            widths: LayoutSideOffsets::new_all_same(self.width),
            details: BorderDetails::Normal(NormalBorder {
                top: side(top),
                right: side(right),
                bottom: side(bottom),
                left: side(left),
                radius: self.radius,
                do_aa: true,
            }),
        })
    }
}

fn corners(radius: BorderRadius, change: impl Fn(LayoutSize) -> LayoutSize) -> BorderRadius {
    BorderRadius {
        top_left: change(radius.top_left),
        top_right: change(radius.top_right),
        bottom_left: change(radius.bottom_left),
        bottom_right: change(radius.bottom_right),
    }
}

/// A corner `by` further out. A sharp one stays sharp, and a small one grows less, as the corners
/// of a spread shadow do.
fn moved(radius: LayoutSize, by: f32) -> LayoutSize {
    let axis = |radius: f32| {
        if by > radius && radius >= 0.0 {
            radius + by * (1.0 + (radius / by - 1.0).powi(3))
        } else {
            (radius + by).max(0.0)
        }
    };
    if radius.width <= 0.0 || radius.height <= 0.0 {
        return LayoutSize::zero();
    }
    LayoutSize::new(axis(radius.width), axis(radius.height))
}

/// The dark and the light side of a line that looks carved.
fn shaded(color: ColorF, dark: bool) -> ColorF {
    let channel = |value: f32| {
        if dark {
            value * 0.67
        } else {
            value + (1.0 - value) * 0.33
        }
    };
    ColorF::new(
        channel(color.r),
        channel(color.g),
        channel(color.b),
        color.a,
    )
}
