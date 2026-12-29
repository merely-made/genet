use paint_list_api::{ClipKind, ClipSpec};

use super::overflow::{InkSpan, LineCut, LineKey, OverflowLine, OverflowMark, cut_line};
use super::*;

pub(super) struct OverflowPaint<Id> {
    cuts: HashMap<LineKey<Id>, LineCut>,
    hidden_atoms: HashSet<Id>,
    marks: HashMap<Id, Vec<PaintCmd>>,
    fonts: HashSet<FontInstanceKey>,
}

impl<Id: Copy + Eq + Hash> OverflowPaint<Id> {
    pub(super) fn new(
        frame: &TextFrame<Id>,
        styles: &StylePlane<Id>,
        layout: &LiveryLayout<Id>,
        scroll_offsets: &HashMap<Id, (f32, f32)>,
        text: &mut TextSystem,
    ) -> Self {
        let mut paint = Self {
            cuts: HashMap::new(),
            hidden_atoms: HashSet::new(),
            marks: HashMap::new(),
            fonts: HashSet::new(),
        };
        for (&owner, lines) in &frame.overflow_lines {
            let Some(style) = styles
                .get(owner)
                .filter(|style| !style.text_overflow.is_clip() && !styles.editing(owner))
            else {
                continue;
            };
            let Some(block) = layout.get(owner) else {
                continue;
            };
            let rtl = style.direction == Direction::Rtl;
            let markers = style.text_overflow.markers(rtl);
            let mut shapes = None;
            let (x, y, w, h) = crate::layout::content_box_rect(style, block);
            let scroll = scroll_offsets.get(&owner).copied().unwrap_or_default();
            for line in lines {
                let mut port = line.inline_port((x + scroll.0, y + scroll.1, w, h));
                port.start += line.line.float_insets[0];
                port.end -= line.line.float_insets[1];
                if port.end <= port.start {
                    continue;
                }
                let clips_left = markers[0].is_some()
                    && line
                        .units
                        .first()
                        .is_some_and(|unit| unit.span.start < port.start);
                let clips_right = markers[1].is_some()
                    && line
                        .units
                        .last()
                        .is_some_and(|unit| unit.span.end > port.end);
                if !clips_left && !clips_right {
                    continue;
                }
                let shapes = shapes.get_or_insert_with(|| {
                    markers
                        .map(|mark| mark.map(|text_value| Marker::shape(text, style, text_value)))
                });
                let widths = shapes
                    .each_ref()
                    .map(|mark| mark.as_ref().map(|mark| mark.width));
                let units: Vec<_> = line.units.iter().map(|unit| unit.span).collect();
                let Some(cut) = cut_line(&units, port, widths, rtl) else {
                    continue;
                };
                for unit in &line.units {
                    if let Some(atom) = unit.atomic.filter(|_| !cut.keep.contains(unit.span)) {
                        paint.hidden_atoms.insert(atom);
                    }
                }
                if style.visibility == livery::values::Visibility::Visible {
                    for (position, shape) in cut.marks.iter().copied().zip(shapes.iter()) {
                        if let (Some(position), Some(shape)) = (position, shape) {
                            shape.paint(
                                line,
                                position,
                                paint.marks.entry(owner).or_default(),
                                &mut paint.fonts,
                            );
                        }
                    }
                }
                paint
                    .cuts
                    .insert(LineKey::new(owner, line.origin, line.line.bounds.y), cut);
            }
        }
        paint
    }

    pub(super) fn fonts(&self) -> impl Iterator<Item = &FontInstanceKey> {
        self.fonts.iter()
    }

    pub(super) fn cut(&self, line: LineKey<Id>) -> Option<InkSpan> {
        self.cuts.get(&line).map(|cut| cut.keep)
    }

    pub(super) fn hides(&self, id: Id) -> bool {
        self.hidden_atoms.contains(&id)
    }

    pub(super) fn take_marks(&mut self, id: Id) -> Option<Vec<PaintCmd>> {
        self.marks.remove(&id)
    }
}

impl<Id> OverflowLine<Id> {
    fn inline_port(&self, (x, y, w, h): (f32, f32, f32, f32)) -> InkSpan {
        match self.vertical {
            Some(placement) if placement.turned_left => InkSpan {
                start: self.origin.1 + placement.inline_size - y - h,
                end: self.origin.1 + placement.inline_size - y,
            },
            Some(_) => InkSpan {
                start: y - self.origin.1,
                end: y + h - self.origin.1,
            },
            None => InkSpan {
                start: x - self.origin.0,
                end: x + w - self.origin.0,
            },
        }
    }

    fn physical(&self, inline: InkSpan) -> Fragment {
        let mut bounds = Fragment {
            x: inline.start,
            width: inline.end - inline.start,
            ..self.line.bounds
        };
        if let Some(vertical) = self.vertical {
            bounds = vertical.physical_rect(bounds, self.line.bounds);
        }
        translate_fragment(&mut bounds, self.origin);
        bounds
    }
}

struct Marker {
    width: f32,
    baseline: f32,
    runs: Vec<ShapedRun<()>>,
}

impl Marker {
    fn shape(text: &mut TextSystem, style: &ComputedValues, mark: &str) -> Self {
        let mut style = style.clone();
        style.text_indent = TextIndent::ZERO;
        style.text_align = TextAlign::Left;
        style.text_align_last = TextAlignLast::Left;
        style.text_wrap_mode = TextWrapMode::Nowrap;
        style.white_space_collapse = WhiteSpaceCollapse::Preserve;
        style.overflow_x = livery::values::Overflow::Visible;
        style.overflow_y = livery::values::Overflow::Visible;
        let placed = text.shape_alone::<()>(mark, &[], &style, f32::INFINITY);
        Self {
            width: placed.first_line_extent.unwrap_or_default(),
            baseline: placed.baselines.map_or(0.0, |(first, _)| first),
            runs: placed
                .items
                .into_iter()
                .filter_map(|item| match item {
                    ShapedItem::Text(run) if !run.glyphs.is_empty() => Some(run),
                    _ => None,
                })
                .collect(),
        }
    }

    fn paint<Id>(
        &self,
        line: &OverflowLine<Id>,
        position: OverflowMark,
        commands: &mut Vec<PaintCmd>,
        fonts: &mut HashSet<FontInstanceKey>,
    ) {
        if self.runs.is_empty() {
            return;
        }
        let clip = line.physical(position.clip);
        let area = crate::paint::bounds(&clip);
        let needs_clip = position.origin < position.clip.start
            || position.origin + self.width > position.clip.end;
        if needs_clip {
            commands.push(PaintCmd::PushClip(ClipSpec {
                kind: ClipKind::Rect(area),
            }));
        }
        let block = line.line.baseline - self.baseline;
        for run in &self.runs {
            let rotation = line
                .vertical
                .filter(|_| !run.upright)
                .map(|vertical| TransformSpec {
                    origin: LayoutPoint::new(0.0, 0.0),
                    transform: vertical.run_transform(line.line.bounds, line.origin),
                    kind: TransformKind::Standard,
                });
            let glyphs = run
                .glyphs
                .iter()
                .map(|glyph| {
                    let x = glyph.point.x + position.origin;
                    let y = glyph.point.y + block;
                    let point = match line.vertical {
                        Some(vertical) if run.upright => LayoutPoint::new(
                            line.origin.0 + vertical.column_end(line.line.bounds) - y,
                            line.origin.1 + x,
                        ),
                        Some(_) => LayoutPoint::new(x, y),
                        None => LayoutPoint::new(line.origin.0 + x, line.origin.1 + y),
                    };
                    GlyphInstance {
                        index: glyph.index,
                        point,
                    }
                })
                .collect();
            if let Some(rotation) = rotation.as_ref() {
                commands.push(PaintCmd::PushTransform(rotation.clone()));
            }
            fonts.insert(run.font_instance);
            run.made_up.draw(
                TextRunItem {
                    placement: CommonPlacement::new(area),
                    font_instance: run.font_instance,
                    font_size: run.font_size,
                    color: run.color,
                    glyphs,
                    options: TextOptions::default(),
                },
                commands,
            );
            if rotation.is_some() {
                commands.push(PaintCmd::PopTransform);
            }
        }
        if needs_clip {
            commands.push(PaintCmd::PopClip);
        }
    }
}
