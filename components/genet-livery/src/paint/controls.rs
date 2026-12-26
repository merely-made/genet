use layout_dom_api::{ElementState, FormControl, MeterLevel, Tick, color_well};
use livery::values::{Appearance, Direction, SystemColor};
use paint_list_api::{PathItem, StrokeStyle};

use super::*;

const TRACK: f32 = 4.0;
const THUMB: f32 = 16.0;
const ARROW: f32 = 4.0;
const ARROW_INSET: f32 = 5.0;
/// How far a curve's handles reach along the sides of a quarter circle.
const QUARTER: f32 = 0.552_284_8;

/// Draws what a form control shows by itself, on top of its background and border.
pub(super) fn paint<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    style: &ComputedValues,
    list: &mut PaintBuilder<'_>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if style.appearance == Appearance::None {
        return;
    }
    let Some(control) = FormControl::of(dom, id) else {
        return;
    };
    let Some(fragment) = fragments.principal_fragment(id) else {
        return;
    };
    let (x, y, width, height) = crate::layout::content_box_rect(style, fragment);
    if !paintable_fragment(fragment) || width <= 0.0 || height <= 0.0 {
        return;
    }
    let system = |color| {
        let color = ComputedColor::System(color);
        resolve_color(&ComputedColor::Absolute(
            styles.used_color_in(style, &color),
        ))
    };
    let off = ElementState::Disabled.holds(dom, id);
    let field = system(SystemColor::Field);
    let accent = if off {
        system(SystemColor::GrayText)
    } else {
        resolve_color(&ComputedColor::Absolute(styles.used_accent(style)))
    };
    let mut pen = Pen {
        area: Area {
            x,
            y,
            width,
            height,
        },
        vertical: style.writing_mode.is_vertical(),
        from_end: style.direction == Direction::Rtl,
        field,
        edge: system(SystemColor::ButtonBorder),
        accent,
        on_accent: opposite(accent),
        ink: resolve_color(&style.color),
        commands: Vec::new(),
    };
    match control {
        FormControl::CheckBox(tick) => pen.check_box(tick),
        FormControl::Radio { on } => pen.radio(on),
        FormControl::Switch { on } => pen.switch(on),
        FormControl::Slider(at) => pen.slider(at),
        FormControl::Progress(at) => pen.progress(at),
        FormControl::Meter { at, level } => pen.meter(at, level),
        FormControl::ColorWell => {
            let [red, green, blue] = color_well(dom, id).map(|part| f32::from(part) / 255.0);
            let color = ColorF::new(red, green, blue, 1.0);
            pen.fill(pen.area.rounded(0.0), color);
            pen.edge(pen.area, 0.0, pen.edge);
        },
        FormControl::DropDown => pen.arrow(),
        FormControl::Button
        | FormControl::File
        | FormControl::Moment
        | FormControl::ListBox { .. } => {},
    }
    list.commands.edit().extend(pen.commands);
}

/// Black or white, whichever is easier to see on a colour.
fn opposite(color: ColorF) -> ColorF {
    let light = 0.299 * color.r + 0.587 * color.g + 0.114 * color.b;
    let shade = if light > 0.6 { 0.0 } else { 1.0 };
    ColorF::new(shade, shade, shade, 1.0)
}

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Area {
    fn inset(self, by: f32) -> Self {
        Self {
            x: self.x + by,
            y: self.y + by,
            width: (self.width - 2.0 * by).max(0.0),
            height: (self.height - 2.0 * by).max(0.0),
        }
    }

    /// The largest square in the middle.
    fn square(self) -> Self {
        let side = self.width.min(self.height);
        Self {
            x: self.x + (self.width - side) / 2.0,
            y: self.y + (self.height - side) / 2.0,
            width: side,
            height: side,
        }
    }

    fn at(self, across: f32, down: f32) -> LayoutPoint {
        LayoutPoint::new(self.x + self.width * across, self.y + self.height * down)
    }

    fn rounded(self, radius: f32) -> Vec<PathCommand> {
        let radius = radius.min(self.width / 2.0).min(self.height / 2.0);
        let (left, top) = (self.x, self.y);
        let (right, bottom) = (left + self.width, top + self.height);
        let point = LayoutPoint::new;
        if radius <= 0.0 {
            return vec![
                PathCommand::MoveTo(point(left, top)),
                PathCommand::LineTo(point(right, top)),
                PathCommand::LineTo(point(right, bottom)),
                PathCommand::LineTo(point(left, bottom)),
                PathCommand::Close,
            ];
        }
        let handle = radius * (1.0 - QUARTER);
        let turn = |control1, control2, to| PathCommand::CurveTo {
            control1,
            control2,
            to,
        };
        vec![
            PathCommand::MoveTo(point(left + radius, top)),
            PathCommand::LineTo(point(right - radius, top)),
            turn(
                point(right - handle, top),
                point(right, top + handle),
                point(right, top + radius),
            ),
            PathCommand::LineTo(point(right, bottom - radius)),
            turn(
                point(right, bottom - handle),
                point(right - handle, bottom),
                point(right - radius, bottom),
            ),
            PathCommand::LineTo(point(left + radius, bottom)),
            turn(
                point(left + handle, bottom),
                point(left, bottom - handle),
                point(left, bottom - radius),
            ),
            PathCommand::LineTo(point(left, top + radius)),
            turn(
                point(left, top + handle),
                point(left + handle, top),
                point(left + radius, top),
            ),
            PathCommand::Close,
        ]
    }

    fn circle(self) -> Vec<PathCommand> {
        self.rounded(self.width.max(self.height))
    }

    fn placement(self) -> CommonPlacement {
        CommonPlacement::new(LayoutRect::new(self.at(0.0, 0.0), self.at(1.0, 1.0)))
    }
}

struct Pen {
    area: Area,
    vertical: bool,
    from_end: bool,
    field: ColorF,
    edge: ColorF,
    accent: ColorF,
    on_accent: ColorF,
    ink: ColorF,
    commands: Vec<PaintCmd>,
}

impl Pen {
    fn fill(&mut self, commands: Vec<PathCommand>, color: ColorF) {
        self.draw(commands, Some(color), None);
    }

    fn stroke(&mut self, commands: Vec<PathCommand>, color: ColorF, width: f32) {
        let stroke = StrokeStyle {
            color,
            width,
            cap: StrokeCap::Round,
            join: StrokeJoin::Round,
            dash: None,
        };
        self.draw(commands, None, Some(stroke));
    }

    fn draw(
        &mut self,
        commands: Vec<PathCommand>,
        fill: Option<ColorF>,
        stroke: Option<StrokeStyle>,
    ) {
        self.commands.push(PaintCmd::DrawPath(PathItem {
            placement: self.area.placement(),
            path: PathData { commands },
            fill,
            stroke,
        }));
    }

    /// A line of one pixel along the inside of an area.
    fn edge(&mut self, area: Area, radius: f32, color: ColorF) {
        let path = area.inset(0.5).rounded(radius);
        self.stroke(path, color, 1.0);
    }

    fn check_box(&mut self, tick: Tick) {
        let area = self.area.square();
        let radius = area.width * 0.16;
        if tick == Tick::Off {
            self.fill(area.rounded(radius), self.field);
            self.edge(area, radius, self.edge);
            return;
        }
        self.fill(area.rounded(radius), self.accent);
        let mark = if tick == Tick::On {
            vec![
                PathCommand::MoveTo(area.at(0.22, 0.53)),
                PathCommand::LineTo(area.at(0.42, 0.73)),
                PathCommand::LineTo(area.at(0.78, 0.3)),
            ]
        } else {
            vec![
                PathCommand::MoveTo(area.at(0.25, 0.5)),
                PathCommand::LineTo(area.at(0.75, 0.5)),
            ]
        };
        self.stroke(mark, self.on_accent, area.width * 0.14);
    }

    fn radio(&mut self, on: bool) {
        let area = self.area.square();
        self.fill(area.circle(), self.field);
        let edge = if on { self.accent } else { self.edge };
        self.edge(area, area.width, edge);
        if on {
            self.fill(area.inset(area.width * 0.24).circle(), self.accent);
        }
    }

    fn switch(&mut self, on: bool) {
        let track = self.area;
        let color = if on { self.accent } else { self.edge };
        self.fill(track.circle(), color);
        let thumb = self.across();
        let at = if on { 1.0 } else { 0.0 };
        let thumb = self.thumb(thumb, at).inset(2.0);
        let face = if on { self.on_accent } else { self.field };
        self.fill(thumb.circle(), face);
    }

    fn slider(&mut self, at: f32) {
        let size = THUMB.min(self.across());
        let groove = self.lane(TRACK.min(size));
        self.fill(groove.rounded(TRACK / 2.0), self.field);
        self.edge(groove, TRACK / 2.0, self.edge);
        let thumb = self.thumb(size, at);
        let along = self.along();
        let reached = if along > 0.0 {
            (at * (along - size) + size / 2.0) / along
        } else {
            0.0
        };
        self.fill(
            self.part(groove, 0.0, reached).rounded(TRACK / 2.0),
            self.accent,
        );
        self.fill(thumb.circle(), self.accent);
    }

    fn progress(&mut self, at: Option<f32>) {
        let radius = self.across() / 4.0;
        self.fill(self.area.rounded(radius), self.field);
        let (from, to) = at.map_or((0.35, 0.65), |at| (0.0, at));
        if to > from {
            let done = self.part(self.area, from, to);
            self.fill(done.rounded(radius), self.accent);
        }
        self.edge(self.area, radius, self.edge);
    }

    fn meter(&mut self, at: f32, level: MeterLevel) {
        let color = match level {
            MeterLevel::Good => ColorF::new(0.06, 0.49, 0.06, 1.0),
            MeterLevel::Fair => ColorF::new(1.0, 0.72, 0.0, 1.0),
            MeterLevel::Poor => ColorF::new(0.85, 0.23, 0.0, 1.0),
        };
        let radius = self.across() / 4.0;
        self.fill(self.area.rounded(radius), self.field);
        if at > 0.0 {
            let filled = self.part(self.area, 0.0, at);
            self.fill(filled.rounded(radius), color);
        }
        self.edge(self.area, radius, self.edge);
    }

    /// The arrow of a drop-down, in the padding after its text.
    fn arrow(&mut self) {
        let whole = self.area;
        let inset = ARROW_INSET.min(
            if self.vertical {
                whole.height
            } else {
                whole.width
            } / 2.0,
        );
        let along = |length: f32| if self.from_end { inset } else { length - inset };
        let (x, y) = if self.vertical {
            (whole.x + whole.width / 2.0, whole.y + along(whole.height))
        } else {
            (whole.x + along(whole.width), whole.y + whole.height / 2.0)
        };
        let half = ARROW / 2.0;
        let path = vec![
            PathCommand::MoveTo(LayoutPoint::new(x - ARROW, y - half)),
            PathCommand::LineTo(LayoutPoint::new(x, y + half)),
            PathCommand::LineTo(LayoutPoint::new(x + ARROW, y - half)),
        ];
        self.stroke(path, self.ink, 1.5);
    }

    fn along(&self) -> f32 {
        if self.vertical {
            self.area.height
        } else {
            self.area.width
        }
    }

    fn across(&self) -> f32 {
        if self.vertical {
            self.area.width
        } else {
            self.area.height
        }
    }

    /// A strip in the middle, as long as the control.
    fn lane(&self, thick: f32) -> Area {
        let area = self.area;
        if self.vertical {
            Area {
                x: area.x + (area.width - thick) / 2.0,
                width: thick,
                ..area
            }
        } else {
            Area {
                y: area.y + (area.height - thick) / 2.0,
                height: thick,
                ..area
            }
        }
    }

    /// The part of an area between two shares of its length, counted from where text starts.
    fn part(&self, area: Area, from: f32, to: f32) -> Area {
        let start = if self.from_end { 1.0 - to } else { from };
        if self.vertical {
            Area {
                y: area.y + area.height * start,
                height: area.height * (to - from),
                ..area
            }
        } else {
            Area {
                x: area.x + area.width * start,
                width: area.width * (to - from),
                ..area
            }
        }
    }

    fn thumb(&self, size: f32, at: f32) -> Area {
        let at = if self.from_end { 1.0 - at } else { at };
        let lane = self.lane(size);
        let start = at * (self.along() - size).max(0.0);
        if self.vertical {
            Area {
                y: lane.y + start,
                height: size,
                ..lane
            }
        } else {
            Area {
                x: lane.x + start,
                width: size,
                ..lane
            }
        }
    }
}
