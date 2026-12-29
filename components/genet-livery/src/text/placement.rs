use super::breaker::LineIndent;
use super::decorations::{leave_edge_spaces, measure_boxes};
use super::line_alignment::TextAlignment;
use super::line_box::InlineBoxes;
use super::line_content::{Piece, PieceKind};
use super::lines::FittedLine;
use super::outlines::is_cjk;
use super::paragraph::AtomicPlace;
use super::shape_input::ShapeInput;
use super::shape_style::line_central_baseline;
use super::shaped::ShapedText;
use super::stats::add_elapsed;
use super::tape::{Position, TabStop, Tape};
use super::*;

impl TextSystem {
    pub(super) fn shape_alone<Id: Copy + Eq + Hash>(
        &mut self,
        text: &str,
        spans: &[SourceSpan<Id>],
        style: &ComputedValues,
        width: f32,
    ) -> Shaped<Id> {
        let paragraph = Paragraph {
            text,
            spans,
            inline_styles: &HashMap::new(),
            style,
            quirks: false,
        };
        self.shape(&paragraph, &[], LineRequest::within(width))
    }

    pub(super) fn shape<Id: Copy + Eq + Hash>(
        &mut self,
        paragraph: &Paragraph<'_, Id>,
        atoms: &[InlineAtom<Id>],
        request: LineRequest<'_>,
    ) -> Shaped<Id> {
        let cuts = atoms
            .iter()
            .filter(|atom| matches!(atom.kind, AtomKind::Atomic(_) | AtomKind::Edge { .. }))
            .map(|atom| atom.index);
        let input = ShapeInput::of(paragraph.text, paragraph.spans, cuts, paragraph.style);
        let shaped = self.shaped_text(Arc::new(input));
        let facts = paragraph.facts(&atomic_places(atoms), &[], &shaped.segments);
        self.place_lines(paragraph, atoms, request, &facts, &shaped)
    }

    pub(super) fn place_lines<Id: Copy + Eq + Hash>(
        &mut self,
        paragraph: &Paragraph<'_, Id>,
        atoms: &[InlineAtom<Id>],
        request: LineRequest<'_>,
        facts: &ParagraphFacts,
        shaped: &ShapedText,
    ) -> Shaped<Id> {
        self.shaping_stats.format_requests = self.shaping_stats.format_requests.saturating_add(1);
        let start = self.now();
        let outer = self
            .line_central_baseline
            .replace(line_central_baseline(paragraph.style));
        let first_hang = self.first_hanging_advance(paragraph, atoms);
        let tab_stops = self.tab_stops(paragraph);
        let tape = Tape {
            paragraph: *paragraph,
            facts,
            shaped,
            atoms,
            tab_stops: &tab_stops,
            min_content: request.is_min_content(),
        };
        let placed = self.place(&tape, request, first_hang);
        self.line_central_baseline = outer;
        add_elapsed(&mut self.shaping_stats.place_ns, start);
        placed
    }

    fn tab_stops<Id>(&mut self, paragraph: &Paragraph<'_, Id>) -> Vec<TabStop> {
        if !paragraph.text.contains('\t') {
            return Vec::new();
        }
        paragraph
            .spans
            .iter()
            .map(|span| {
                if !paragraph.text[span.range.clone()].contains('\t') {
                    return TabStop::default();
                }
                TabStop {
                    size: self.tab_size(&span.style, paragraph.style),
                    least: self.ch_advance(&span.style) / 2.0,
                }
            })
            .collect()
    }

    fn tab_size(&mut self, style: &ComputedValues, block: &ComputedValues) -> f32 {
        match style.tab_size {
            TabSize::Number(number) => {
                let font_size = crate::paint::used_font_size(block);
                let letter = spacing_px(block.letter_spacing, font_size).unwrap_or(0.0);
                let word = spacing_px(block.word_spacing, font_size).unwrap_or(0.0);
                number.max(0.0) * (self.space_advance(block) + letter + word).max(0.0)
            },
            TabSize::Length(length) => {
                let font_size = crate::paint::used_font_size(style);
                length.unit.to_px(length.value, font_size, 16.0).max(0.0)
            },
        }
    }

    fn place<Id: Copy + Eq + Hash>(
        &mut self,
        tape: &Tape<'_, Id>,
        request: LineRequest<'_>,
        first_hang: f32,
    ) -> Shaped<Id> {
        let style = tape.paragraph.style;
        let boxes = InlineBoxes::of(self, &tape.paragraph, tape.atoms);
        let alignment = TextAlignment::of(style);
        let indent = line_indent(style, request);
        let mut fonts = vec![None; tape.shaped.runs.len()];
        let mut placed = Shaped::default();
        let mut previous = None;
        let mut at = Position::default();
        let mut top = 0.0;
        while at != tape.end() {
            let mut indent = indent.after(previous);
            if previous.is_none() {
                indent -= first_hang;
            }
            let mut line = request.fit(tape, &boxes, at, top, indent);
            let ending = line.content.line.ending;
            let bottom = line.top + line.line_box.height;
            if !line.line_box.phantom {
                let counted = if request.is_min_content() {
                    0.0
                } else {
                    line.content.ends.hanging_if_needed
                };
                let extent = line.content.width + counted + indent;
                placed.content_inline_extent = placed.content_inline_extent.max(extent);
                if previous.is_none() {
                    placed.first_line_extent = Some(extent);
                }
                let baseline = line.top + line.line_box.baseline();
                let first = placed.baselines.map_or(baseline, |(first, _)| first);
                placed.baselines = Some((first, baseline));
                placed.lines.push((line.top, bottom));
                if request.intrinsic.is_none() && overflow::has_inline_clip(style) {
                    let float_insets = if request.constraints.is_some() && request.width.is_finite()
                    {
                        [
                            line.band.inline_start,
                            (request.width - line.band.inline_start - line.band.inline_size)
                                .max(0.0),
                        ]
                    } else {
                        [0.0; 2]
                    };
                    placed.overflow_lines.push(PaintLine {
                        bounds: Fragment {
                            x: line.band.inline_start,
                            y: line.top,
                            width: line.band.inline_size,
                            height: line.line_box.height,
                        },
                        baseline,
                        float_insets,
                    });
                }
            }
            let available = line.band.inline_size - indent;
            let shift = alignment.place(tape, &mut line.content, available);
            line.content.reorder(tape);
            let mut x = line.band.inline_start + shift;
            if style.direction == Direction::Ltr {
                x += indent;
            }
            x = line.content.position(tape, x);
            if !line.line_box.phantom {
                if style.direction == Direction::Ltr {
                    x -= line.content.ends.hanging + line.content.ends.hanging_if_needed;
                }
                placed.right = placed.right.max(x);
            }
            let emitted = placed.items.len();
            for piece in &line.content.pieces {
                self.place_piece(tape, &boxes, &line, piece, &mut fonts, &mut placed);
            }
            leave_edge_spaces(&mut placed.items[emitted..]);
            place_inline_boxes(tape, &boxes, &line, &mut placed.items);
            at = line.content.line.end;
            top = bottom;
            previous = Some(ending);
        }
        measure_boxes(&mut placed.items);
        placed
    }

    fn place_piece<Id: Copy + Eq + Hash>(
        &mut self,
        tape: &Tape<'_, Id>,
        boxes: &InlineBoxes<Id>,
        line: &FittedLine<Id>,
        piece: &Piece,
        fonts: &mut [Option<FontInstanceKey>],
        placed: &mut Shaped<Id>,
    ) {
        let line_fragment = Fragment {
            x: piece.x,
            y: line.top,
            width: (piece.end - piece.x).max(0.0),
            height: line.line_box.height.max(0.0),
        };
        let position = boxes.position(tape, piece);
        let baseline = line.top
            + position.map_or(line.line_box.baseline(), |(anchor, _)| {
                line.line_box.baseline_of(anchor)
            });
        let (span, clusters) = match &piece.kind {
            PieceKind::Text { span, clusters } => (*span, clusters.clone()),
            PieceKind::Atom(atom) => {
                let atom = &tape.atoms[*atom];
                match atom.kind {
                    AtomKind::Atomic(_) => {
                        let above = position.map_or(0.0, |(_, (above, _))| above);
                        placed.items.push(ShapedItem::Box(ShapedBox {
                            source: atom.source,
                            kind: BoxKind::Atomic,
                            line_y: line.top,
                            fragment: Fragment {
                                x: line_fragment.x + atom.margin_left,
                                y: baseline - above + atom.margin_top,
                                width: atom.fragment.width,
                                height: atom.fragment.height,
                            },
                            line_fragment,
                        }));
                    },
                    AtomKind::Anchor => {
                        placed.positioned_anchors.push((atom.source, line_fragment));
                    },
                    AtomKind::Edge { .. } | AtomKind::Empty | AtomKind::Space => {},
                }
                return;
            },
        };
        let source_span = span.map(|index| &tape.paragraph.spans[index]);
        let metrics = span
            .and_then(|index| boxes.first_letter(index))
            .unwrap_or_else(|| boxes.metrics(source_span.map_or(&[], |span| &span.owners)));
        let fragment = content_area(line, line_fragment, metrics, baseline);
        if let Some(SpanKind::Break(source) | SpanKind::Opportunity(source)) =
            source_span.map(|span| &span.kind)
        {
            placed.items.push(ShapedItem::Box(ShapedBox {
                source: *source,
                kind: BoxKind::Break,
                line_y: line.top,
                fragment,
                line_fragment,
            }));
            return;
        }
        let run_index = tape.shaped.clusters[clusters.start].run as usize;
        let run = &tape.shaped.runs[run_index];
        let font_instance = *fonts[run_index].get_or_insert_with(|| self.intern_font(run));
        let mut text = ShapedRun {
            source: source_span.and_then(|span| span.source),
            kind: source_span.map_or(SpanKind::Text, |span| span.kind),
            owners: source_span.map_or_else(Vec::new, |span| span.owners.clone()),
            line_y: line.top,
            fragment,
            line_fragment,
            font_instance,
            font_size: run.size,
            color: text_color(source_span.map_or(tape.paragraph.style, |span| &span.style)),
            made_up: run.made_up,
            dress: source_span.map_or(Dress::Fixed, SourceSpan::dress),
            lines: RunLines {
                baseline: baseline + run.baseline_shift,
                ..self.run_lines(tape, boxes, line, piece, source_span, baseline)
            },
            glyphs: Vec::with_capacity(clusters.len()),
            overflow_ink: Vec::new(),
            clusters: Vec::new(),
            upright: run.upright,
        };
        let own = source_span
            .zip(span)
            .filter(|(span, _)| matches!(span.kind, SpanKind::Text))
            .and_then(|(span, index)| {
                let source = span.source?;
                let start = source_start(tape.paragraph.spans, index, source);
                Some((source, start, span.range.clone()))
            });
        if own.is_some() {
            text.clusters.reserve_exact(clusters.len());
        }
        let rtl = piece.level % 2 == 1;
        let record_ink = placed
            .overflow_lines
            .last()
            .is_some_and(|paint| paint.bounds.y == line.top);
        let mut x = piece.x;
        let mut place = |index: usize| {
            let cluster = &tape.shaped.clusters[index];
            let advance = line.content.advance(index);
            let covered = cluster.text_range();
            let written = &tape.paragraph.text[covered.clone()];
            text.lines.is_cjk |= written.chars().any(is_cjk);
            if !written.chars().all(char::is_whitespace) {
                let (from, _) = text.lines.said.unwrap_or((x, 0.0));
                text.lines.said = Some((from, x + advance.max(0.0)));
            }
            let dropped = line.content.is_dropped(tape, index);
            let first_glyph = text.glyphs.len();
            if !tape.is_tab(index) && !dropped {
                let mut pen = x + line.content.lead(index);
                for glyph in tape.shaped.glyphs_of(cluster) {
                    let y = baseline + run.baseline_shift + glyph.y;
                    text.glyphs.push(GlyphInstance {
                        index: glyph.id,
                        point: LayoutPoint::new(pen + glyph.x, y),
                    });
                    pen += glyph.advance;
                }
            }
            if record_ink && !dropped && (advance > 0.0 || first_glyph != text.glyphs.len()) {
                text.overflow_ink.push(ClusterInk {
                    span: overflow::InkSpan {
                        start: x,
                        end: x + advance.max(0.0),
                    },
                    glyphs: first_glyph..text.glyphs.len(),
                });
            }
            if let Some((source, source_start, range)) = &own {
                let start = covered.start.max(range.start);
                let end = covered.end.min(range.end);
                if start < end {
                    text.clusters.push(ShapedCluster {
                        source: *source,
                        range: start - source_start..end - source_start,
                        fragment: Fragment {
                            x,
                            y: line.top,
                            width: advance.max(0.0),
                            height: line_fragment.height,
                        },
                        rtl,
                    });
                }
            }
            x += advance;
        };
        if rtl {
            clusters.rev().for_each(&mut place);
        } else {
            clusters.for_each(&mut place);
        }
        placed.items.push(ShapedItem::Text(text));
    }
}

impl TextSystem {
    fn run_lines<Id: Copy + Eq + Hash>(
        &mut self,
        tape: &Tape<'_, Id>,
        boxes: &InlineBoxes<Id>,
        line: &FittedLine<Id>,
        piece: &Piece,
        span: Option<&SourceSpan<Id>>,
        baseline: f32,
    ) -> RunLines<Id> {
        let base = |owner: &Id| {
            let baseline = line.top + line.line_box.baseline_of(boxes.anchor_of(*owner));
            (*owner, LineBase::new(boxes.metrics_of(*owner), baseline))
        };
        let own = span
            .filter(|span| matches!(span.dress(), Dress::Generated(_)))
            .map(|span| LineBase::new(self.box_metrics(&span.style), baseline));
        RunLines {
            baseline,
            from: piece.x,
            to: piece.end.max(piece.x),
            said: None,
            start: piece.x,
            central: line_central_baseline(tape.paragraph.style),
            is_cjk: false,
            root: LineBase::new(boxes.metrics(&[]), line.top + line.line_box.baseline()),
            boxes: span.map_or_else(Vec::new, |span| span.owners.iter().map(base).collect()),
            own,
            turn: None,
        }
    }
}

struct OpenBox<Id> {
    source: Id,
    start: f32,
    end: f32,
}

fn place_inline_boxes<Id: Copy + Eq + Hash>(
    tape: &Tape<'_, Id>,
    boxes: &InlineBoxes<Id>,
    line: &FittedLine<Id>,
    items: &mut Vec<ShapedItem<Id>>,
) {
    let mut close = |open: OpenBox<Id>| {
        let line_fragment = Fragment {
            x: open.start,
            y: line.top,
            width: (open.end - open.start).max(0.0),
            height: line.line_box.height.max(0.0),
        };
        let baseline = line.top + line.line_box.baseline_of(boxes.anchor_of(open.source));
        items.push(ShapedItem::Box(ShapedBox {
            source: open.source,
            kind: BoxKind::Inline,
            line_y: line.top,
            fragment: content_area(line, line_fragment, boxes.metrics_of(open.source), baseline),
            line_fragment,
        }));
    };
    let mut open: Vec<OpenBox<Id>> = Vec::new();
    for piece in &line.content.pieces {
        let (owners, own) = match &piece.kind {
            PieceKind::Text { span, .. } => {
                let span = span.map(|span| &tape.paragraph.spans[span]);
                (span.map_or(&[][..], |span| &span.owners), None)
            },
            PieceKind::Atom(atom) => {
                let atom = &tape.atoms[*atom];
                let is_own = match atom.kind {
                    AtomKind::Anchor => continue,
                    AtomKind::Edge {
                        paint, is_cloned, ..
                    } => paint && !(is_cloned && line.line_box.phantom),
                    AtomKind::Empty => true,
                    AtomKind::Atomic(_) | AtomKind::Space => false,
                };
                (atom.owners.as_slice(), is_own.then_some(atom.source))
            },
        };
        let end = piece.end;
        let mut depth = 0;
        for source in owners.iter().copied().chain(own) {
            if open.get(depth).is_some_and(|open| open.source != source) {
                open.drain(depth..).rev().for_each(&mut close);
            }
            match open.get_mut(depth) {
                Some(open) => open.end = end,
                None => open.push(OpenBox {
                    source,
                    start: piece.x,
                    end,
                }),
            }
            depth += 1;
        }
        open.drain(depth..).rev().for_each(&mut close);
    }
    open.into_iter().rev().for_each(close);
}

fn content_area<Id>(
    line: &FittedLine<Id>,
    line_fragment: Fragment,
    metrics: metrics::FontBoxMetrics,
    baseline: f32,
) -> Fragment {
    if line.line_box.phantom {
        return line_fragment;
    }
    let ascent = metrics.ascent.round();
    Fragment {
        y: baseline - ascent,
        height: (ascent + metrics.descent.round()).max(0.0),
        ..line_fragment
    }
}

fn line_indent(style: &ComputedValues, request: LineRequest<'_>) -> LineIndent {
    let font_size = crate::paint::used_font_size(style);
    let percentage_basis = if request.intrinsic.is_some() {
        0.0
    } else {
        request.width
    };
    LineIndent {
        amount: style
            .text_indent
            .length
            .to_px(font_size, font_size, percentage_basis),
        each_line: style.text_indent.each_line,
        hanging: style.text_indent.hanging,
    }
}

pub(super) fn atomic_places<Id>(atoms: &[InlineAtom<Id>]) -> Vec<AtomicPlace<'_, Id>> {
    atoms
        .iter()
        .filter(|atom| matches!(atom.kind, AtomKind::Atomic(_)))
        .map(|atom| AtomicPlace {
            index: atom.index,
            owners: &atom.owners,
        })
        .collect()
}
