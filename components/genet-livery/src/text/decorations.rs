use std::{cell::RefCell, rc::Rc};

use buckram::PseudoElement;
use livery::values::{
    Float, TextDecorationLine, TextDecorationStyle, TextDecorationThickness, TextUnderlineOffset,
    Visibility,
};
use paint_list_api::{
    ClipKind, ClipSpec, DashPattern, PathCommand, PathData, RectItem, StrokeCap, StrokeItem,
    StrokeJoin,
};

use super::*;
use crate::layout::signed_length_percentage_px;
use crate::paint::used_font_size;

/// Whose colour and visibility a text is painted with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Dress {
    Element,
    Generated(PseudoElement),
    Fixed,
}

impl<Id> SourceSpan<Id> {
    pub(super) fn dress(&self) -> Dress {
        match self.kind {
            _ if self.first_letter => Dress::Fixed,
            SpanKind::Text => Dress::Element,
            SpanKind::Generated(Some(pseudo)) => Dress::Generated(pseudo),
            _ => Dress::Fixed,
        }
    }
}

/// Where the letters of one box stand on a line.
#[derive(Clone, Copy, Debug)]
pub(super) struct LineBase {
    size: f32,
    baseline: f32,
    ascent: f32,
    descent: f32,
    underline: Option<f32>,
}

impl LineBase {
    pub(super) fn new(metrics: FontBoxMetrics, baseline: f32) -> Self {
        Self {
            size: metrics.font_size,
            baseline,
            ascent: metrics.ascent,
            descent: metrics.descent,
            underline: metrics.underline,
        }
    }
}

/// What a run of text needs to have lines drawn on it, whichever box asks for them.
#[derive(Clone, Debug)]
pub(super) struct RunLines<Id> {
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) said: Option<(f32, f32)>,
    pub(super) start: f32,
    pub(super) central: bool,
    pub(super) root: LineBase,
    pub(super) boxes: Vec<(Id, LineBase)>,
    pub(super) own: Option<LineBase>,
    pub(super) turn: Option<TransformSpec>,
}

impl<Id: Copy> RunLines<Id> {
    pub(super) fn placed<Node>(
        &self,
        node: &mut impl FnMut(Id) -> Option<Node>,
        turn: Option<TransformSpec>,
    ) -> RunLines<Node> {
        let placed = |&(id, base): &(Id, LineBase)| Some((node(id)?, base));
        RunLines {
            from: self.from,
            to: self.to,
            said: self.said,
            start: self.start,
            central: self.central,
            root: self.root,
            boxes: self.boxes.iter().filter_map(placed).collect(),
            own: self.own,
            turn,
        }
    }
}

/// Takes the spaces at both ends of a line from what gets lines.
pub(super) fn leave_edge_spaces<Id>(line: &mut [ShapedItem<Id>]) {
    let (first, last) = line
        .iter()
        .filter_map(|item| match item {
            ShapedItem::Text(run) => run.lines.said,
            ShapedItem::InlineBox {
                edge: false,
                line_fragment,
                ..
            } if line_fragment.width > 0.0 => {
                Some((line_fragment.x, line_fragment.x + line_fragment.width))
            },
            _ => None,
        })
        .fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(first, last), (from, to)| (first.min(from), last.max(to)),
        );
    for item in line {
        if let ShapedItem::Text(run) = item {
            run.lines.start = first;
            run.lines.from = run.lines.from.max(first);
            run.lines.to = run.lines.to.min(last);
        }
    }
}

/// Knows which boxes draw lines on the text inside them.
pub(crate) struct Decorators<'a, Id> {
    styles: &'a StylePlane<Id>,
    outside: &'a dyn Fn(Id) -> Option<Id>,
    is_item: &'a dyn Fn(Id) -> bool,
    known: RefCell<HashMap<Id, Rc<[Id]>>>,
}

/// The element a decoration reaches `id` from.
pub(crate) fn decorated_from<D: LayoutDom>(dom: &D, id: D::NodeId) -> Option<D::NodeId> {
    let is_svg = |id| {
        dom.element_name(id)
            .is_some_and(|name| name.ns.as_str() == "http://www.w3.org/2000/svg")
    };
    let is_quirky_table = dom.quirks_mode() == QuirksMode::Quirks
        && dom.element_name(id).is_some_and(|name| {
            &*name.local == "table"
                && matches!(name.ns.as_str(), "" | "http://www.w3.org/1999/xhtml")
        });
    let parent = layout_dom_api::flat_parent(dom, id)?;
    let is_picture = is_svg(id) && !is_svg(parent);
    (!is_quirky_table && !is_picture).then_some(parent)
}

impl<'a, Id: Copy + Eq + Hash> Decorators<'a, Id> {
    pub(crate) fn new(
        styles: &'a StylePlane<Id>,
        outside: &'a dyn Fn(Id) -> Option<Id>,
        is_item: &'a dyn Fn(Id) -> bool,
    ) -> Self {
        Self {
            styles,
            outside,
            is_item,
            known: RefCell::default(),
        }
    }

    fn element_of(&self, source: Id) -> Option<Id> {
        match self.styles.get(source) {
            Some(_) => Some(source),
            None => (self.outside)(source),
        }
    }

    pub(super) fn dress(&self, source: Id, dress: Dress) -> Option<&'a ComputedValues> {
        match dress {
            Dress::Element | Dress::Fixed => self.styles.get(self.element_of(source)?),
            Dress::Generated(pseudo) => self.styles.generated_style(source, pseudo),
        }
    }

    pub(super) fn color(&self, style: &ComputedValues, color: &ComputedColor) -> ColorF {
        resolve_color(&ComputedColor::Absolute(
            self.styles.used_color_in(style, color),
        ))
    }

    fn starts_anew(&self, style: &ComputedValues, is_item: impl FnOnce() -> bool) -> bool {
        style.float != Float::None
            || matches!(style.position, Position::Absolute | Position::Fixed)
            || matches!(
                style.display,
                Display::InlineBlock | Display::InlineTable | Display::InlineGrid
            ) && !is_item()
    }

    /// The boxes whose lines go over text directly inside `id`, from the outside in.
    fn around(&self, id: Id) -> Rc<[Id]> {
        let mut climbed = Vec::new();
        let mut next = Some(id);
        let mut boxes = loop {
            let Some(id) = next else {
                break Rc::default();
            };
            if let Some(known) = self.known.borrow().get(&id) {
                break Rc::clone(known);
            }
            climbed.push(id);
            next = match self.styles.get(id) {
                Some(style) if self.starts_anew(style, || (self.is_item)(id)) => None,
                _ => (self.outside)(id),
            };
        };
        for id in climbed.into_iter().rev() {
            let draws = self.styles.get(id).is_some_and(|style| {
                style.text_decoration_line != TextDecorationLine::NONE
                    && style.display != Display::Contents
            });
            if draws {
                boxes = boxes.iter().copied().chain([id]).collect();
            }
            self.known.borrow_mut().insert(id, Rc::clone(&boxes));
        }
        boxes
    }

    pub(super) fn lines(
        &self,
        source: Id,
        dress: Dress,
        run: &RunLines<Id>,
        origin: (f64, f64),
    ) -> DrawnLines {
        let mut drawn = DrawnLines::default();
        if run.from >= run.to || !self.styles.draws_lines() {
            return drawn;
        }
        let place = |x: f32, along: f64| (f64::from(x) + along).round() as f32;
        let mut pen = Pen {
            from: place(run.from, origin.0),
            to: place(run.to, origin.0),
            start: place(run.start, origin.0),
            down: origin.1,
            central: run.central,
            drawn: &mut drawn,
        };
        let own = match dress {
            Dress::Generated(pseudo) => self.styles.generated_style(source, pseudo),
            _ => None,
        };
        if !own.is_some_and(|style| self.starts_anew(style, || false))
            && let Some(element) = self.element_of(source)
        {
            for id in self.around(element).iter() {
                let Some(style) = self.styles.get(*id) else {
                    continue;
                };
                let base = run.boxes.iter().find(|(owner, _)| owner == id);
                pen.draw(self, style, base.map_or(run.root, |(_, base)| *base));
            }
        }
        if let Some(style) = own {
            pen.draw(self, style, run.own.unwrap_or(run.root));
        }
        drawn
    }
}

/// The lines below and above the letters, and those through them.
#[derive(Default)]
pub(super) struct DrawnLines {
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

struct Pen<'a> {
    from: f32,
    to: f32,
    start: f32,
    down: f64,
    central: bool,
    drawn: &'a mut DrawnLines,
}

impl Pen<'_> {
    fn draw<Id>(&mut self, given: &Decorators<'_, Id>, style: &ComputedValues, base: LineBase)
    where
        Id: Copy + Eq + Hash,
    {
        let asked = style.text_decoration_line;
        if asked == TextDecorationLine::NONE {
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
        let under = base.baseline
            + match style.text_underline_offset {
                _ if self.central => base.descent,
                TextUnderlineOffset::Auto => (thickness / 2.0).ceil().max(1.0),
                TextUnderlineOffset::Length(_) => 0.0,
            }
            + match style.text_underline_offset {
                TextUnderlineOffset::Auto => 0.0,
                TextUnderlineOffset::Length(length) => {
                    signed_length_percentage_px(length, size, base.size)
                },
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
                self.line(
                    under,
                    thickness,
                    Grows::Down,
                    TextDecorationStyle::Wavy,
                    color,
                );
            }
        }
        let color = given.color(style, &style.text_decoration_color);
        if color.a <= 0.0 {
            return;
        }
        let kind = style.text_decoration_style;
        if asked.contains(TextDecorationLine::UNDERLINE) {
            self.line(under, thickness, Grows::Down, kind, color);
        }
        if asked.contains(TextDecorationLine::OVERLINE) {
            let over = base.baseline - base.ascent.round();
            self.line(over, thickness, Grows::Up, kind, color);
        }
        if asked.contains(TextDecorationLine::LINE_THROUGH) {
            self.line(through, thickness, Grows::Both, kind, color);
        }
    }

    fn line(
        &mut self,
        at: f32,
        thickness: f32,
        grows: Grows,
        kind: TextDecorationStyle,
        color: ColorF,
    ) {
        let at = (f64::from(at) + self.down) as f32;
        let top = |thick: f32| match grows {
            Grows::Down => at.round(),
            Grows::Up => at.round() - thick,
            Grows::Both => (at - thick / 2.0).round(),
        };
        let mut commands = Vec::new();
        match kind {
            TextDecorationStyle::Solid => commands.push(self.bar(top(thickness), thickness, color)),
            TextDecorationStyle::Double => {
                let top = top(thickness * 2.0 + 1.0);
                commands.push(self.bar(top, thickness, color));
                commands.push(self.bar(top + thickness + 1.0, thickness, color));
            },
            TextDecorationStyle::Dotted | TextDecorationStyle::Dashed => {
                commands.push(self.broken(top(thickness), thickness, kind, color));
            },
            TextDecorationStyle::Wavy => {
                let wave = Wave::of(thickness);
                self.wavy(top(wave.height), wave, color, &mut commands);
            },
        }
        match grows {
            Grows::Both => self.drawn.over.append(&mut commands),
            Grows::Down | Grows::Up => self.drawn.under.append(&mut commands),
        }
    }

    fn area(&self, top: f32, height: f32) -> LayoutRect {
        LayoutRect::new(
            LayoutPoint::new(self.from, top),
            LayoutPoint::new(self.to, top + height),
        )
    }

    fn bar(&self, top: f32, thickness: f32, color: ColorF) -> PaintCmd {
        PaintCmd::DrawRect(RectItem {
            placement: CommonPlacement::new(self.area(top, thickness)),
            color,
        })
    }

    fn broken(
        &self,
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
            placement: CommonPlacement::new(self.area(top, thickness)),
            path: PathData {
                commands: vec![
                    PathCommand::MoveTo(LayoutPoint::new(self.from, middle)),
                    PathCommand::LineTo(LayoutPoint::new(self.to, middle)),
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
                offset: (self.from - self.start + lead) % (dash + gap),
            }),
        })
    }

    fn wavy(&self, top: f32, wave: Wave, color: ColorF, commands: &mut Vec<PaintCmd>) {
        let middle = top + wave.height / 2.0;
        let length = wave.step * 2.0;
        let mut x = self.start + ((self.from - self.start) / length).floor() * length;
        let mut path = vec![PathCommand::MoveTo(LayoutPoint::new(x, middle))];
        while x < self.to {
            path.push(PathCommand::CurveTo {
                control1: LayoutPoint::new(x + wave.step, middle + wave.reach),
                control2: LayoutPoint::new(x + wave.step, middle - wave.reach),
                to: LayoutPoint::new(x + length, middle),
            });
            x += length;
        }
        let area = self.area(top, wave.height);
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

impl<Id: Copy + Eq + Hash> PreparedCommand<Id> {
    pub(super) fn emit(self, given: &Decorators<'_, Id>, commands: &mut Vec<PaintCmd>) {
        let Self {
            source,
            dress,
            rotation,
            lines,
            glyph_origin,
            mut run,
            ..
        } = self;
        let style = given.dress(source, dress);
        let shown = style.is_none_or(|style| style.visibility == Visibility::Visible);
        if let Some(style) = style
            && dress != Dress::Fixed
        {
            if !shown {
                return;
            }
            run.color = given.color(style, &style.color);
        }
        let turned = rotation.is_some();
        let turn = rotation.or_else(|| lines.turn.clone());
        let origin = if turn.is_some() {
            (0.0, 0.0)
        } else {
            glyph_origin
        };
        let mut drawn = match shown {
            true => given.lines(source, dress, &lines, origin),
            false => DrawnLines::default(),
        };
        let inside = |mut inner: Vec<PaintCmd>, commands: &mut Vec<PaintCmd>| match &turn {
            _ if inner.is_empty() => {},
            Some(turn) => {
                commands.push(PaintCmd::PushTransform(turn.clone()));
                commands.append(&mut inner);
                commands.push(PaintCmd::PopTransform);
            },
            None => commands.append(&mut inner),
        };
        if turned {
            drawn.under.push(PaintCmd::DrawText(run));
            drawn.under.append(&mut drawn.over);
            inside(drawn.under, commands);
        } else {
            inside(drawn.under, commands);
            commands.push(draw_glyphs_at(run, glyph_origin));
            inside(drawn.over, commands);
        }
    }
}

/// Paints the lines of a text in the colour that fills its letters.
pub(crate) fn recolor(commands: &mut [PaintCmd], color: ColorF) {
    for command in commands {
        match command {
            PaintCmd::DrawText(run) => run.color = color,
            PaintCmd::DrawRect(line) => line.color = color,
            PaintCmd::DrawStroke(line) => line.color = color,
            _ => {},
        }
    }
}
