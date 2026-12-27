use super::line_content::{LineContent, Piece, PieceKind};
use super::metrics::FontBoxMetrics;
use super::paragraph::{EndOfLine, Paragraph};
use super::tape::Tape;
use super::*;

pub(super) struct InlineBoxes<Id> {
    root: FontBoxMetrics,
    strut: (f32, f32),
    fonts: HashMap<Id, FontBoxMetrics>,
    placements: HashMap<Id, Placement>,
    anchors: HashMap<Id, Anchor<Id>>,
    first_letters: HashMap<usize, FontBoxMetrics>,
    quirks: Option<HashSet<Id>>,
}

pub(super) struct LineBox<Id> {
    extents: LineExtents<Id>,
    above: f32,
    pub(super) height: f32,
    pub(super) phantom: bool,
}

#[derive(Clone, Copy)]
struct Placement {
    value: VerticalAlign,
    extent: (f32, f32),
    raise: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) struct Anchor<Id> {
    group: Option<(Id, VerticalAlign)>,
    raise: f32,
}

struct LineExtents<Id> {
    above: f32,
    below: f32,
    held: Vec<(Id, VerticalAlign, f32, f32)>,
}

impl<Id: Copy + Eq + Hash> InlineBoxes<Id> {
    pub(super) fn of(
        text: &mut TextSystem,
        paragraph: &Paragraph<'_, Id>,
        atoms: &[InlineAtom<Id>],
    ) -> Self {
        let root = text.box_metrics(paragraph.style);
        let fonts = paragraph
            .inline_styles
            .iter()
            .map(|(id, style)| (*id, text.box_metrics(style)))
            .collect::<HashMap<_, _>>();
        let parents = parents(paragraph, atoms);
        let placements = paragraph
            .inline_styles
            .iter()
            .map(|(id, style)| {
                let parent = parents.get(id).map_or(root, |parent| fonts[parent]);
                (*id, Placement::of(style, fonts[id], parent))
            })
            .collect::<HashMap<_, _>>();
        let mut anchors = HashMap::new();
        for id in placements.keys() {
            anchor_of(*id, &parents, &placements, &mut anchors);
        }
        Self {
            root,
            strut: leading_extent(
                root.ascent,
                root.descent,
                used_line_height(paragraph.style, root),
            ),
            fonts,
            placements,
            anchors,
            first_letters: (paragraph.spans.iter().enumerate())
                .filter(|(_, span)| span.first_letter)
                .map(|(index, span)| (index, text.box_metrics(&span.style)))
                .collect(),
            quirks: paragraph.quirks.then(|| {
                atoms
                    .iter()
                    .filter(|atom| matches!(atom.kind, AtomKind::Edge { paint: true, .. }))
                    .map(|atom| atom.source)
                    .collect()
            }),
        }
    }

    pub(super) fn line_box(&self, tape: &Tape<'_, Id>, content: &LineContent) -> LineBox<Id> {
        let phantom = content.is_phantom(tape);
        let mut extents = LineExtents::new();
        if self.quirks.is_none() {
            extents.include(Anchor::root(), self.strut);
        }
        let mut seen = Vec::new();
        let mut only_a_break = false;
        for piece in &content.pieces {
            let (owners, counts) = match &piece.kind {
                PieceKind::Atom(atom) => {
                    let atom = &tape.atoms[*atom];
                    if matches!(atom.kind, AtomKind::Anchor) {
                        continue;
                    }
                    if matches!(atom.kind, AtomKind::Edge { .. }) {
                        self.include_boxes(&mut extents, &mut seen, &[atom.source]);
                    }
                    let left_out = self.quirks.is_some() && matches!(atom.kind, AtomKind::Empty);
                    (atom.owners.as_slice(), !left_out)
                },
                PieceKind::Text { span, clusters } => {
                    let span = span.map(|span| &tape.paragraph.spans[span]);
                    let owners = span.map_or(&[][..], |span| &span.owners);
                    let is_wbr =
                        span.is_some_and(|span| matches!(span.kind, SpanKind::Opportunity(_)));
                    let newline = (clusters.clone())
                        .all(|cluster| tape.end_of_line(cluster) == EndOfLine::Breaks);
                    let dropped = (clusters.clone()).all(|index| content.is_dropped(tape, index));
                    let bare = (newline || is_wbr) && self.innermost(owners).is_none();
                    only_a_break |= bare;
                    (owners, self.quirks.is_none() || !(dropped || bare))
                },
            };
            if counts && let Some((anchor, extent)) = self.position(tape, piece) {
                extents.include(anchor, extent);
            }
            self.include_boxes(&mut extents, &mut seen, owners);
        }
        if only_a_break && extents.is_empty() {
            extents.include(Anchor::root(), self.strut);
        }
        let (above, height) = if phantom {
            (0.0, 0.0)
        } else {
            extents.resolve()
        };
        LineBox {
            extents,
            above,
            height,
            phantom,
        }
    }

    pub(super) fn position(
        &self,
        tape: &Tape<'_, Id>,
        piece: &Piece,
    ) -> Option<(Anchor<Id>, (f32, f32))> {
        match &piece.kind {
            PieceKind::Text { span, clusters } => {
                Some(self.text_position(tape, *span, clusters.clone()))
            },
            PieceKind::Atom(atom) => self.atom_position(&tape.atoms[*atom]),
        }
    }

    pub(super) fn metrics(&self, owners: &[Id]) -> FontBoxMetrics {
        self.innermost(owners)
            .map_or(self.root, |owner| self.fonts[&owner])
    }

    pub(super) fn metrics_of(&self, source: Id) -> FontBoxMetrics {
        self.fonts.get(&source).copied().unwrap_or(self.root)
    }

    pub(super) fn anchor_of(&self, source: Id) -> Anchor<Id> {
        self.anchors
            .get(&source)
            .copied()
            .unwrap_or_else(Anchor::root)
    }

    pub(super) fn first_letter(&self, span: usize) -> Option<FontBoxMetrics> {
        self.first_letters.get(&span).copied()
    }

    fn innermost(&self, owners: &[Id]) -> Option<Id> {
        owners
            .iter()
            .rev()
            .copied()
            .find(|id| self.placements.contains_key(id))
    }

    fn text_position(
        &self,
        tape: &Tape<'_, Id>,
        index: Option<usize>,
        mut clusters: Range<usize>,
    ) -> (Anchor<Id>, (f32, f32)) {
        let span = index.map(|index| &tape.paragraph.spans[index]);
        let (anchor, mut extent) = span
            .and_then(|span| self.innermost(&span.owners))
            .map_or((Anchor::root(), self.strut), |owner| {
                (self.anchors[&owner], self.placements[&owner].extent)
            });
        if let Some((span, metrics)) = span.zip(index.and_then(|index| self.first_letter(index))) {
            extent = leading_extent(
                metrics.ascent,
                metrics.descent,
                used_line_height(&span.style, metrics),
            );
        }
        let drawn = clusters.find(|cluster| tape.end_of_line(*cluster) != EndOfLine::Breaks);
        if let Some(cluster) = drawn
            && span.is_some_and(|span| matches!(span.style.line_height, CssLineHeight::Normal))
        {
            let run = &tape.shaped.runs[tape.shaped.clusters[cluster].run as usize];
            let (above, below) = leading_extent(
                run.ascent,
                run.descent,
                normal_line_height(run.ascent, run.descent, run.leading),
            );
            extent = (extent.0.max(above), extent.1.max(below));
        }
        (anchor, extent)
    }

    fn atom_position(&self, atom: &InlineAtom<Id>) -> Option<(Anchor<Id>, (f32, f32))> {
        match atom.kind {
            AtomKind::Edge { .. } | AtomKind::Anchor | AtomKind::Space => None,
            AtomKind::Empty => {
                let placement = self.placements.get(&atom.source)?;
                Some((self.anchors[&atom.source], placement.extent))
            },
            AtomKind::Atomic(_) => {
                let extent = (atom.baseline, atom.line_box_height - atom.baseline);
                let raise = vertical_align_raise(
                    atom.vertical_align,
                    atom.font_size,
                    atom.line_height,
                    extent,
                    self.metrics(&atom.owners),
                );
                let anchor = match raise {
                    Some(raise) => self
                        .innermost(&atom.owners)
                        .map_or(Anchor::root(), |parent| self.anchors[&parent])
                        .raised(raise),
                    None => Anchor {
                        group: Some((atom.source, atom.vertical_align)),
                        raise: 0.0,
                    },
                };
                Some((anchor, extent))
            },
        }
    }

    fn include_boxes(&self, extents: &mut LineExtents<Id>, seen: &mut Vec<Id>, boxes: &[Id]) {
        for id in boxes {
            let plain = self
                .quirks
                .as_ref()
                .is_some_and(|edged| !edged.contains(id));
            if plain || seen.contains(id) {
                continue;
            }
            seen.push(*id);
            if let Some(placement) = self.placements.get(id) {
                extents.include(self.anchors[id], placement.extent);
            }
        }
    }
}

impl<Id: Copy + Eq> LineBox<Id> {
    pub(super) fn baseline(&self) -> f32 {
        self.above
    }

    pub(super) fn baseline_of(&self, anchor: Anchor<Id>) -> f32 {
        let group = anchor.group.and_then(|(id, value)| {
            let &(_, _, above, below) = self.extents.held.iter().find(|held| held.0 == id)?;
            Some(if matches!(value, VerticalAlign::Bottom) {
                self.height - below
            } else {
                above
            })
        });
        group.unwrap_or(self.above) - anchor.raise
    }
}

impl Placement {
    fn of(style: &ComputedValues, metrics: FontBoxMetrics, parent: FontBoxMetrics) -> Self {
        let line_height = used_line_height(style, metrics);
        let extent = leading_extent(metrics.ascent, metrics.descent, line_height);
        Self {
            value: style.vertical_align,
            extent,
            raise: vertical_align_raise(
                style.vertical_align,
                crate::paint::used_font_size(style),
                line_height,
                extent,
                parent,
            ),
        }
    }
}

impl<Id> Anchor<Id> {
    fn root() -> Self {
        Self {
            group: None,
            raise: 0.0,
        }
    }

    fn raised(self, raise: f32) -> Self {
        Self {
            group: self.group,
            raise: self.raise + raise,
        }
    }
}

impl<Id: Copy + Eq> LineExtents<Id> {
    fn new() -> Self {
        Self {
            above: f32::NEG_INFINITY,
            below: f32::NEG_INFINITY,
            held: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        !self.above.is_finite() && self.held.is_empty()
    }

    fn include(&mut self, anchor: Anchor<Id>, (above, below): (f32, f32)) {
        let (above, below) = (above + anchor.raise, below - anchor.raise);
        let Some((id, value)) = anchor.group else {
            self.above = self.above.max(above);
            self.below = self.below.max(below);
            return;
        };
        match self.held.iter_mut().find(|held| held.0 == id) {
            Some(held) => {
                held.2 = held.2.max(above);
                held.3 = held.3.max(below);
            },
            None => self.held.push((id, value, above, below)),
        }
    }

    fn resolve(&self) -> (f32, f32) {
        let (mut above, mut below) = if self.above.is_finite() {
            (self.above, self.below)
        } else {
            (0.0, 0.0)
        };
        for &(_, value, held_above, held_below) in &self.held {
            let height = held_above + held_below;
            if height > above + below {
                if matches!(value, VerticalAlign::Top) {
                    below = height - above;
                } else {
                    above = height - below;
                }
            }
        }
        (above, above + below)
    }
}

fn parents<Id: Copy + Eq + Hash>(
    paragraph: &Paragraph<'_, Id>,
    atoms: &[InlineAtom<Id>],
) -> HashMap<Id, Id> {
    let spans = paragraph
        .spans
        .iter()
        .map(|span| (span.owners.as_slice(), None));
    let elements = atoms.iter().map(|atom| {
        let own = matches!(atom.kind, AtomKind::Edge { .. } | AtomKind::Empty);
        (atom.owners.as_slice(), own.then_some(atom.source))
    });
    let mut parents = HashMap::new();
    for (owners, own) in spans.chain(elements) {
        let mut parent = None;
        for id in owners.iter().copied().chain(own) {
            if paragraph.inline_styles.contains_key(&id) {
                if let Some(parent) = parent {
                    parents.insert(id, parent);
                }
                parent = Some(id);
            }
        }
    }
    parents
}

fn anchor_of<Id: Copy + Eq + Hash>(
    id: Id,
    parents: &HashMap<Id, Id>,
    placements: &HashMap<Id, Placement>,
    anchors: &mut HashMap<Id, Anchor<Id>>,
) -> Anchor<Id> {
    if let Some(anchor) = anchors.get(&id) {
        return *anchor;
    }
    let placement = placements[&id];
    let anchor = match placement.raise {
        Some(raise) => parents
            .get(&id)
            .map_or(Anchor::root(), |parent| {
                anchor_of(*parent, parents, placements, anchors)
            })
            .raised(raise),
        None => Anchor {
            group: Some((id, placement.value)),
            raise: 0.0,
        },
    };
    anchors.insert(id, anchor);
    anchor
}
