use livery::values::{
    TextDecorationLine, TextDecorationSkipInk, TextDecorationStyle, TextDecorationThickness,
    TextUnderlineOffset, UnderlineHeight, UnderlineSide,
};
use paint_list_api::{
    ClipKind, ClipSpec, DashPattern, PathCommand, PathData, RectItem, StrokeCap, StrokeItem,
    StrokeJoin,
};

use super::super::outlines::{Ink, Letters};
use super::super::*;
use super::{Decorators, LineBase};
use crate::layout::signed_length_percentage_px;
use crate::paint::used_font_size;

/// The lines below and above the letters, and those through them.
#[derive(Default)]
pub(in crate::text) struct DrawnLines {
    pub(super) under: Vec<PaintCmd>,
    pub(super) over: Vec<PaintCmd>,
}

/// Which way a line grows from the place it is named by.
#[derive(Clone, Copy)]
enum Grows {
    Down,
    Up,
    Both,
}

/// How far a line keeps away from a letter at most.
const MOST_ROOM: f32 = 13.0;

pub(super) struct Pen<'a> {
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) start: f32,
    pub(super) down: f64,
    pub(super) central: bool,
    pub(super) is_cjk: bool,
    pub(super) letters: &'a Letters,
    pub(super) ink: Ink<'a>,
    pub(super) drawn: &'a mut DrawnLines,
}

/// One line that a box asks for.
#[derive(Clone, Copy)]
struct Asked {
    at: f32,
    thickness: f32,
    grows: Grows,
    kind: TextDecorationStyle,
    color: ColorF,
    skips: bool,
}

impl Pen<'_> {
    pub(super) fn draw<Id>(
        &mut self,
        given: &Decorators<'_, Id>,
        style: &ComputedValues,
        base: LineBase,
        language: impl FnOnce() -> bool,
    ) where
        Id: Copy + Eq + Hash,
    {
        let asked = style.text_decoration_line;
        if asked == TextDecorationLine::NONE || self.from >= self.to {
            return;
        }
        let size = used_font_size(style);
        let own = base.size / 10.0;
        let thickness = match style.text_decoration_thickness {
            TextDecorationThickness::Auto => own,
            TextDecorationThickness::FromFont => base.underline.unwrap_or(own),
            TextDecorationThickness::Length(length) => {
                signed_length_percentage_px(length, size, base.size)
            },
        };
        let thickness = thickness.floor().max(1.0);
        let offset = match style.text_underline_offset {
            TextUnderlineOffset::Auto => None,
            TextUnderlineOffset::Length(length) => {
                Some(signed_length_percentage_px(length, size, base.size))
            },
        };
        let position = style.text_underline_position;
        let below = match (position.height, base.underline_depth) {
            _ if self.central => base.descent,
            (UnderlineHeight::Under, _) => base.descent,
            (UnderlineHeight::FromFont, Some(depth)) => depth,
            _ if offset.is_none() => (thickness / 2.0).ceil().max(1.0),
            _ => 0.0,
        };
        let is_turned = self.central
            && match position.side {
                UnderlineSide::Left => false,
                UnderlineSide::Right => true,
                UnderlineSide::Auto => language(),
            };
        let top = base.baseline - base.ascent.round();
        let (under, over) = match is_turned {
            true => (
                (top - offset.unwrap_or_default(), Grows::Up),
                (base.baseline + base.descent, Grows::Down),
            ),
            false => (
                (
                    base.baseline + below + offset.unwrap_or_default(),
                    Grows::Down,
                ),
                (top, Grows::Up),
            ),
        };
        let through = match self.central {
            true => base.baseline,
            false => base.baseline - base.ascent / 3.0,
        };
        for (wrong, color) in [
            (TextDecorationLine::SPELLING_ERROR, SPELLING),
            (TextDecorationLine::GRAMMAR_ERROR, GRAMMAR),
        ] {
            if asked.contains(wrong) {
                self.line(Asked {
                    at: under.0,
                    thickness,
                    grows: under.1,
                    kind: TextDecorationStyle::Wavy,
                    color,
                    skips: false,
                });
            }
        }
        let color = given.color(style, &style.text_decoration_color);
        if color.a <= 0.0 && !given.only_shape {
            return;
        }
        let skips = match style.text_decoration_skip_ink {
            TextDecorationSkipInk::Auto => !self.is_cjk,
            TextDecorationSkipInk::None => false,
            TextDecorationSkipInk::All => true,
        };
        for (line, (at, grows), skips) in [
            (TextDecorationLine::UNDERLINE, under, skips),
            (TextDecorationLine::OVERLINE, over, skips),
            (
                TextDecorationLine::LINE_THROUGH,
                (through, Grows::Both),
                false,
            ),
        ] {
            if asked.contains(line) {
                self.line(Asked {
                    at,
                    thickness,
                    grows,
                    kind: style.text_decoration_style,
                    color,
                    skips,
                });
            }
        }
    }

    /// The parts of a line between the letters that reach into it.
    fn parts(&self, top: f32, height: f32, thickness: f32) -> Vec<(f32, f32)> {
        let room = thickness.min(MOST_ROOM);
        let mut parts = Vec::new();
        let mut next = self.from;
        for (from, to) in self.letters.across(&self.ink, top, top + height) {
            if from - room > next {
                parts.push((next, (from - room).min(self.to)));
            }
            next = next.max(to + room);
            if next >= self.to {
                return parts;
            }
        }
        parts.push((next, self.to));
        parts
    }

    fn line(&mut self, asked: Asked) {
        let Asked {
            at,
            thickness,
            grows,
            kind,
            color,
            skips,
        } = asked;
        let at = (f64::from(at) + self.down) as f32;
        let top = |thick: f32| match grows {
            Grows::Down => at.round(),
            Grows::Up => at.round() - thick,
            Grows::Both => (at - thick / 2.0).round(),
        };
        let wave = Wave::of(thickness);
        let height = match kind {
            TextDecorationStyle::Double => thickness * 2.0 + 1.0,
            TextDecorationStyle::Wavy => wave.height,
            _ => thickness,
        };
        let top = top(height);
        let parts = match skips {
            true => self.parts(top, height, thickness),
            false => vec![(self.from, self.to)],
        };
        let mut commands = Vec::new();
        for part in parts {
            match kind {
                TextDecorationStyle::Solid => {
                    commands.push(bar(part, top, thickness, color));
                },
                TextDecorationStyle::Double => {
                    commands.push(bar(part, top, thickness, color));
                    commands.push(bar(part, top + thickness + 1.0, thickness, color));
                },
                TextDecorationStyle::Dotted | TextDecorationStyle::Dashed => {
                    commands.push(self.broken(part, top, thickness, kind, color));
                },
                TextDecorationStyle::Wavy => self.wavy(part, top, wave, color, &mut commands),
            }
        }
        match grows {
            Grows::Both => self.drawn.over.append(&mut commands),
            Grows::Down | Grows::Up => self.drawn.under.append(&mut commands),
        }
    }

    fn broken(
        &self,
        (from, to): (f32, f32),
        top: f32,
        thickness: f32,
        kind: TextDecorationStyle,
        color: ColorF,
    ) -> PaintCmd {
        let round = kind == TextDecorationStyle::Dotted && thickness >= 3.0;
        let (dash, gap) = match kind {
            TextDecorationStyle::Dotted if round => (f32::EPSILON, thickness * 2.0),
            TextDecorationStyle::Dotted => (thickness, thickness),
            _ if thickness >= 3.0 => (thickness * 2.0, thickness),
            _ => (thickness * 3.0, thickness * 2.0),
        };
        let lead = if round { thickness * 1.5 } else { 0.0 };
        let middle = top + thickness / 2.0;
        PaintCmd::DrawStroke(StrokeItem {
            placement: CommonPlacement::new(area((from, to), top, thickness)),
            path: PathData {
                commands: vec![
                    PathCommand::MoveTo(LayoutPoint::new(from, middle)),
                    PathCommand::LineTo(LayoutPoint::new(to, middle)),
                ],
            },
            color,
            width: thickness,
            cap: if round {
                StrokeCap::Round
            } else {
                StrokeCap::Butt
            },
            join: StrokeJoin::Miter,
            dash: Some(DashPattern {
                intervals: vec![dash, gap],
                offset: (from - self.start + lead) % (dash + gap),
            }),
        })
    }

    fn wavy(
        &self,
        (from, to): (f32, f32),
        top: f32,
        wave: Wave,
        color: ColorF,
        commands: &mut Vec<PaintCmd>,
    ) {
        let middle = top + wave.height / 2.0;
        let length = wave.step * 2.0;
        let mut x = self.start + ((from - self.start) / length).floor() * length;
        let mut path = vec![PathCommand::MoveTo(LayoutPoint::new(x, middle))];
        while x < to {
            path.push(PathCommand::CurveTo {
                control1: LayoutPoint::new(x + wave.step, middle + wave.reach),
                control2: LayoutPoint::new(x + wave.step, middle - wave.reach),
                to: LayoutPoint::new(x + length, middle),
            });
            x += length;
        }
        let area = area((from, to), top, wave.height);
        commands.push(PaintCmd::PushClip(ClipSpec {
            kind: ClipKind::Rect(area),
        }));
        commands.push(PaintCmd::DrawStroke(StrokeItem {
            placement: CommonPlacement::new(area),
            path: PathData { commands: path },
            color,
            width: wave.thickness,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            dash: None,
        }));
        commands.push(PaintCmd::PopClip);
    }
}

fn area((from, to): (f32, f32), top: f32, height: f32) -> LayoutRect {
    LayoutRect::new(
        LayoutPoint::new(from, top),
        LayoutPoint::new(to, top + height),
    )
}

fn bar(part: (f32, f32), top: f32, thickness: f32, color: ColorF) -> PaintCmd {
    PaintCmd::DrawRect(RectItem {
        placement: CommonPlacement::new(area(part, top, thickness)),
        color,
    })
}

const SPELLING: ColorF = ColorF::new(1.0, 0.0, 0.0, 1.0);
const GRAMMAR: ColorF = ColorF::new(0.0, 0.5, 0.0, 1.0);

#[derive(Clone, Copy)]
struct Wave {
    thickness: f32,
    step: f32,
    reach: f32,
    height: f32,
}

impl Wave {
    /// How far such a curve goes from its middle, as a share of its control points' distance.
    const SWING: f32 = 0.288_675_13;

    fn of(thickness: f32) -> Self {
        let unit = thickness.max(2.0);
        let reach = unit * 3.0;
        Self {
            thickness,
            step: unit * 2.0,
            reach,
            height: (reach * Self::SWING * 2.0 + thickness).ceil() + 1.0,
        }
    }
}
