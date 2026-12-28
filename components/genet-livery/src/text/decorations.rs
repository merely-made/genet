use std::{cell::RefCell, rc::Rc};

use buckram::PseudoElement;
use kurbo::Affine;
use layout_dom_api::{element_language, language_matches};
use livery::values::{
    BoxDecorationBreak, Float, Length, TextDecorationInset, TextDecorationLine, Visibility,
};

mod pen;

use super::outlines::{Ink, Letters};
use super::shadows::Pictures;
use super::*;
use crate::paint::{Pixels, affine, is_blockified_item, used_font_size};
use pen::{DrawnLines, Pen};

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
    underline_depth: Option<f32>,
    piece: Piece,
}

/// How much of a letter's size `auto` leaves free at both ends of a line.
const AUTO_INSET: f32 = 0.08;

/// What one line holds of a box: from where to where, and whether the box starts or ends there.
#[derive(Clone, Copy, Debug)]
struct Piece {
    from: f32,
    to: f32,
    starts: bool,
    ends: bool,
}

impl Piece {
    fn over(from: f32, to: f32) -> Self {
        Self {
            from,
            to,
            starts: true,
            ends: true,
        }
    }

    /// Where the lines of this box start and end on one run of its text.
    fn ends_on(self, (from, to): (f32, f32), style: &ComputedValues, size: f32) -> (f32, f32) {
        if style.text_decoration_inset == TextDecorationInset::ZERO {
            return (from, to);
        }
        let (start, end) = match style.text_decoration_inset {
            TextDecorationInset::Auto => (size * AUTO_INSET, size * AUTO_INSET),
            TextDecorationInset::Ends { start, end } => {
                let px = |by: Length| by.unit.to_px(by.value, used_font_size(style), 16.0);
                (px(start), px(end))
            },
        };
        let each = style.box_decoration_break == BoxDecorationBreak::Clone;
        let start = if each || self.starts { start } else { 0.0 };
        let end = if each || self.ends { end } else { 0.0 };
        let (left, right) = match style.direction {
            Direction::Ltr => (start, end),
            Direction::Rtl => (end, start),
        };
        let (first, last) = (self.from + left, self.to - right);
        (
            if from <= self.from {
                first
            } else {
                from.max(first)
            },
            if to >= self.to { last } else { to.min(last) },
        )
    }

    fn with(self, other: Self) -> Self {
        Self {
            from: self.from.min(other.from),
            to: self.to.max(other.to),
            ..self
        }
    }
}

impl LineBase {
    pub(super) fn new(metrics: FontBoxMetrics, baseline: f32) -> Self {
        Self {
            piece: Piece::over(0.0, 0.0),
            size: metrics.font_size,
            baseline,
            ascent: metrics.ascent,
            descent: metrics.descent,
            underline: metrics.underline,
            underline_depth: metrics.underline_depth,
        }
    }
}

/// What a run of text needs to have lines drawn on it, whichever box asks for them.
#[derive(Clone, Debug)]
pub(super) struct RunLines<Id> {
    pub(super) baseline: f32,
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) said: Option<(f32, f32)>,
    pub(super) start: f32,
    pub(super) central: bool,
    pub(super) is_cjk: bool,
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
            baseline: self.baseline,
            from: self.from,
            to: self.to,
            said: self.said,
            start: self.start,
            central: self.central,
            is_cjk: self.is_cjk,
            root: self.root,
            boxes: self.boxes.iter().filter_map(placed).collect(),
            own: self.own,
            turn,
        }
    }
}

/// Tells every run how far the boxes around it reach on its line.
pub(super) fn measure_boxes<Id: Copy + Eq + Hash>(items: &mut [ShapedItem<Id>]) {
    type Pieces<Id> = HashMap<Option<Id>, Vec<(f32, Piece)>>;
    let mut pieces: Pieces<Id> = HashMap::new();
    let runs = items.iter_mut().filter_map(|item| match item {
        ShapedItem::Text(run) if run.lines.from < run.lines.to => {
            Some((run.line_y, &mut run.lines))
        },
        _ => None,
    });
    let mut runs: Vec<_> = runs.collect();
    for (line, run) in &mut runs {
        let reach = Piece::over(run.from, run.to);
        if let Some(own) = &mut run.own {
            own.piece = reach;
        }
        for id in run.boxes.iter().map(|(id, _)| Some(*id)).chain([None]) {
            let known = pieces.entry(id).or_default();
            match known.last_mut() {
                Some((last, piece)) if last == line => *piece = piece.with(reach),
                _ => known.push((*line, reach)),
            }
        }
    }
    for known in pieces.values_mut() {
        let last = known.len() - 1;
        for (at, (_, piece)) in known.iter_mut().enumerate() {
            (piece.starts, piece.ends) = (at == 0, at == last);
        }
    }
    let piece = |id: Option<Id>, line: f32| {
        let known = pieces.get(&id)?.iter();
        known
            .rev()
            .find(|(at, _)| *at == line)
            .map(|(_, piece)| *piece)
    };
    for (line, run) in runs {
        run.root.piece = piece(None, line).unwrap_or(run.root.piece);
        for (id, base) in &mut run.boxes {
            base.piece = piece(Some(*id), line).unwrap_or(base.piece);
        }
    }
}

/// Takes the spaces at both ends of a line from what gets lines.
pub(super) fn leave_edge_spaces<Id>(line: &mut [ShapedItem<Id>]) {
    let (first, last) = line
        .iter()
        .filter_map(|item| match item {
            ShapedItem::Text(run) => run.lines.said,
            ShapedItem::Box(shown)
                if shown.kind == BoxKind::Atomic && shown.line_fragment.width > 0.0 =>
            {
                let line = shown.line_fragment;
                Some((line.x, line.x + line.width))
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
    pub(super) styles: &'a StylePlane<Id>,
    around: &'a dyn Surroundings<Id>,
    pub(super) letters: Letters,
    known: RefCell<HashMap<Id, Rc<[Id]>>>,
    pub(super) only_shape: bool,
    pub(super) pictures: Pictures,
}

/// What the lines on a text depend on beside the styles.
pub(crate) trait Surroundings<Id> {
    /// The element a decoration reaches `id` from.
    fn outside(&self, id: Id) -> Option<Id>;
    fn is_item(&self, id: Id) -> bool;
    /// Whether vertical text in this language has its underline on the right.
    fn underlines_right(&self, id: Id) -> bool;
}

pub(crate) struct InDocument<'a, D: LayoutDom> {
    pub(crate) dom: &'a D,
    pub(crate) layout: &'a LiveryLayout<D::NodeId>,
}

impl<D: LayoutDom> Surroundings<D::NodeId> for InDocument<'_, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    fn outside(&self, id: D::NodeId) -> Option<D::NodeId> {
        decorated_from(self.dom, id)
    }

    fn is_item(&self, id: D::NodeId) -> bool {
        is_blockified_item(self.layout, id)
    }

    fn underlines_right(&self, id: D::NodeId) -> bool {
        let language = element_language(self.dom, id);
        ["ja", "ko", "mn"]
            .iter()
            .any(|range| language_matches(range, language))
    }
}

fn decorated_from<D: LayoutDom>(dom: &D, id: D::NodeId) -> Option<D::NodeId> {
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
        around: &'a dyn Surroundings<Id>,
        letters: Letters,
    ) -> Self {
        letters.next_round();
        Self {
            styles,
            around,
            letters,
            known: RefCell::default(),
            only_shape: false,
            pictures: Pictures::default(),
        }
    }

    /// The same lines, also those in a transparent colour.
    pub(crate) fn as_shapes(&self) -> Self {
        Self {
            known: self.known.clone(),
            letters: self.letters.clone(),
            only_shape: true,
            pictures: Pictures::default(),
            ..*self
        }
    }

    fn element_of(&self, source: Id) -> Option<Id> {
        match self.styles.get(source) {
            Some(_) => Some(source),
            None => self.around.outside(source),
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
    fn deciding(&self, id: Id) -> Rc<[Id]> {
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
                Some(style) if self.starts_anew(style, || self.around.is_item(id)) => None,
                _ => self.around.outside(id),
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
        ink: Ink<'_>,
    ) -> DrawnLines {
        let mut drawn = DrawnLines::default();
        if run.from >= run.to || !self.styles.draws_lines() {
            return drawn;
        }
        let place = |x: f32, along: f64| (f64::from(x) + along).round() as f32;
        let mut pen = Pen {
            from: 0.0,
            to: 0.0,
            start: place(run.start, origin.0),
            down: origin.1,
            central: run.central,
            is_cjk: run.is_cjk,
            letters: &self.letters,
            ink,
            drawn: &mut drawn,
        };
        let own = match dress {
            Dress::Generated(pseudo) => self.styles.generated_style(source, pseudo),
            _ => None,
        };
        let element = self.element_of(source);
        let right = |id: Option<Id>| id.is_some_and(|id| self.around.underlines_right(id));
        if !own.is_some_and(|style| self.starts_anew(style, || false))
            && let Some(element) = element
        {
            for id in self.deciding(element).iter() {
                let Some(style) = self.styles.get(*id) else {
                    continue;
                };
                let base = run.boxes.iter().find(|(owner, _)| owner == id);
                let base = base.map_or(run.root, |(_, base)| *base);
                let (from, to) = base.piece.ends_on((run.from, run.to), style, base.size);
                (pen.from, pen.to) = (place(from, origin.0), place(to, origin.0));
                pen.draw(self, style, base, || right(Some(*id)));
            }
        }
        if let Some(style) = own {
            let base = run.own.unwrap_or(run.root);
            let (from, to) = base.piece.ends_on((run.from, run.to), style, base.size);
            (pen.from, pen.to) = (place(from, origin.0), place(to, origin.0));
            pen.draw(self, style, base, || right(element));
        }
        drawn
    }
}

impl<Id: Copy + Eq + Hash> PreparedCommand<Id> {
    pub(super) fn emit(self, given: &Decorators<'_, Id>, commands: &mut Vec<PaintCmd>) {
        let Self {
            source,
            made_up,
            dress,
            mut rotation,
            lines,
            glyph_origin,
            bounds,
            font_instance,
            font_size,
            color,
            glyphs,
            ..
        } = self;
        let mut run = TextRunItem {
            placement: CommonPlacement::new(crate::paint::bounds(&bounds)),
            font_instance,
            font_size,
            color,
            glyphs,
            options: TextOptions::default(),
        };
        let from = commands.len();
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
        let pixels = Pixels::per_unit(given.styles.dots_per_pixel());
        let letters = match &mut rotation {
            Some(turn) => {
                let transform = &mut turn.transform;
                transform.m41 += pixels.shift_of(transform.m41 + transform.m21 * lines.baseline);
                glyph_origin
            },
            None if lines.turn.is_some() => glyph_origin,
            None => {
                let across = pixels.shift_of(glyph_origin.1 as f32 + lines.baseline);
                (glyph_origin.0, glyph_origin.1 + f64::from(across))
            },
        };
        let turned = rotation.is_some();
        let turn = rotation.or_else(|| lines.turn.clone());
        let origin = if turn.is_some() {
            (0.0, 0.0)
        } else {
            (letters.0, glyph_origin.1)
        };
        let place = match (turned, &turn) {
            (true, _) => Affine::IDENTITY,
            (false, Some(turn)) => affine(turn).inverse() * Affine::translate(letters),
            (false, None) => Affine::translate(letters),
        };
        let ink = Ink {
            run: &run,
            made_up,
            place,
        };
        let mut drawn = match shown {
            true => given.lines(source, dress, &lines, origin, ink),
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
            made_up.draw(run, &mut drawn.under);
            drawn.under.append(&mut drawn.over);
            inside(drawn.under, commands);
        } else {
            inside(drawn.under, commands);
            made_up.draw(moved_glyphs(run, letters), commands);
            inside(drawn.over, commands);
        }
        if let Some(style) = style {
            given.cast(style, commands, from);
        }
    }
}
