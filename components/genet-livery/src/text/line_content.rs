use super::breaker::{Ending, Line};
use super::line_ends::LineEnds;
use super::paragraph::EndOfLine;
use super::tape::{Item, Tape};
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum PieceKind {
    Text {
        span: Option<usize>,
        clusters: Range<usize>,
    },
    Atom(usize),
}

#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub(super) kind: PieceKind,
    pub(super) level: u8,
    pub(super) x: f32,
    pub(super) end: f32,
}

pub(super) struct LineContent {
    pub(super) line: Line,
    pub(super) pieces: Vec<Piece>,
    pub(super) ends: LineEnds,
    pub(super) width: f32,
    advances: Vec<f32>,
    leads: Vec<f32>,
}

impl LineContent {
    pub(super) fn of<Id: Copy + Eq + Hash>(tape: &Tape<'_, Id>, line: Line, origin: f32) -> Self {
        let items = tape.items(line.start, line.end).collect::<Vec<_>>();
        let mut advances = Vec::with_capacity(line.end.cluster - line.start.cluster);
        let mut x = origin;
        for item in &items {
            x += match *item {
                Item::Atom(atom) => tape.atoms[atom].line_width,
                Item::Cluster(cluster) => {
                    let advance = tape.advance(cluster, x);
                    advances.push(advance);
                    advance
                },
            };
        }
        let ends = LineEnds::of(tape, line, &items, &advances);
        for (cluster, advance) in (line.start.cluster..).zip(&mut advances) {
            if cluster >= ends.dropped_from && tape.end_of_line(cluster) == EndOfLine::Vanishes {
                x -= std::mem::take(advance);
            }
        }
        let mut content = Self {
            line,
            pieces: Vec::new(),
            width: x - origin - ends.hanging - ends.hanging_if_needed,
            ends,
            advances,
            leads: Vec::new(),
        };
        content.pieces = content.pieces_of(tape, &items);
        content
    }

    pub(super) fn advance(&self, cluster: usize) -> f32 {
        self.advances[cluster - self.line.start.cluster]
    }

    pub(super) fn lead(&self, cluster: usize) -> f32 {
        self.leads
            .get(cluster - self.line.start.cluster)
            .copied()
            .unwrap_or(0.0)
    }

    pub(super) fn is_dropped<Id: Copy + Eq + Hash>(
        &self,
        tape: &Tape<'_, Id>,
        cluster: usize,
    ) -> bool {
        cluster >= self.ends.dropped_from && tape.end_of_line(cluster) == EndOfLine::Vanishes
    }

    pub(super) fn is_phantom<Id: Copy + Eq + Hash>(&self, tape: &Tape<'_, Id>) -> bool {
        self.line.ending != Ending::Forced
            && self.pieces.iter().all(|piece| match &piece.kind {
                PieceKind::Text { clusters, .. } => clusters
                    .clone()
                    .all(|cluster| self.is_dropped(tape, cluster)),
                PieceKind::Atom(atom) => matches!(
                    tape.atoms[*atom].kind,
                    AtomKind::Empty
                        | AtomKind::Anchor
                        | AtomKind::Space
                        | AtomKind::Edge {
                            is_cloned: true,
                            ..
                        }
                ),
            })
    }

    pub(super) fn expand(&mut self, clusters: impl Iterator<Item = (usize, f32, f32)>) {
        self.leads = vec![0.0; self.advances.len()];
        for (cluster, before, after) in clusters {
            let index = cluster - self.line.start.cluster;
            self.advances[index] += before + after;
            self.leads[index] = before;
        }
    }

    /// Advance in the same order as the glyphs. Adding a subtotal at each
    /// span boundary would let a change of colour move the next letter.
    pub(super) fn position<Id>(&mut self, tape: &Tape<'_, Id>, mut x: f32) -> f32 {
        let start = self.line.start.cluster;
        for piece in &mut self.pieces {
            piece.x = x;
            match &piece.kind {
                PieceKind::Atom(atom) => x += tape.atoms[*atom].line_width,
                PieceKind::Text { clusters, .. } => {
                    let advances = &self.advances[clusters.start - start..clusters.end - start];
                    if piece.level % 2 == 1 {
                        advances.iter().rev().for_each(|advance| x += advance);
                    } else {
                        advances.iter().for_each(|advance| x += advance);
                    }
                },
            }
            piece.end = x;
        }
        x
    }

    fn pieces_of<Id: Copy + Eq + Hash>(&self, tape: &Tape<'_, Id>, items: &[Item]) -> Vec<Piece> {
        let levels = &tape.facts.levels;
        let trailing_from = if levels.is_plain() {
            usize::MAX
        } else {
            self.trailing_white_space(tape, items)
        };
        let spans = tape.paragraph.spans;
        let mut span = tape
            .shaped
            .clusters
            .get(self.line.start.cluster)
            .map_or(0, |first| {
                spans.partition_point(|span| span.range.end <= first.text_start())
            });
        let mut pieces: Vec<Piece> = Vec::new();
        for item in items {
            let (kind, level) = match *item {
                Item::Atom(atom) => {
                    let level = match tape.atoms[atom].kind {
                        AtomKind::Atomic(ordinal) => levels.at_atomic(ordinal),
                        _ => levels.base,
                    };
                    (PieceKind::Atom(atom), level)
                },
                Item::Cluster(index) => {
                    let cluster = &tape.shaped.clusters[index];
                    let start = cluster.text_start();
                    while spans.get(span).is_some_and(|span| span.range.end <= start) {
                        span += 1;
                    }
                    let of = spans
                        .get(span)
                        .is_some_and(|span| span.range.start <= start)
                        .then_some(span);
                    let level = if index >= trailing_from && !self.is_dropped(tape, index) {
                        levels.base
                    } else {
                        levels.at_text(start)
                    };
                    if let Some(piece) = pieces.last_mut()
                        && piece.level == level
                        && let PieceKind::Text { span, clusters } = &mut piece.kind
                        && *span == of
                        && tape.shaped.clusters[clusters.start].run == cluster.run
                    {
                        clusters.end = index + 1;
                        continue;
                    }
                    let clusters = index..index + 1;
                    (PieceKind::Text { span: of, clusters }, level)
                },
            };
            pieces.push(Piece {
                kind,
                level,
                x: 0.0,
                end: 0.0,
            });
        }
        pieces
    }

    fn trailing_white_space<Id: Copy + Eq + Hash>(
        &self,
        tape: &Tape<'_, Id>,
        items: &[Item],
    ) -> usize {
        let mut from = self.line.end.cluster;
        for item in items.iter().rev() {
            match *item {
                Item::Atom(atom) if tape.atoms[atom].is_atomic() => break,
                Item::Atom(_) => {},
                Item::Cluster(cluster)
                    if bidi::is_trailing_white_space(tape.character(cluster)) =>
                {
                    from = cluster;
                },
                Item::Cluster(_) => break,
            }
        }
        from
    }
}
