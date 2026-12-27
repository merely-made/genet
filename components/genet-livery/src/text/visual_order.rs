use std::cmp::Reverse;

use super::breaker::Ending;
use super::line_content::{LineContent, Piece, PieceKind};
use super::tape::{Item, Tape};
use super::*;

impl LineContent {
    pub(super) fn reorder<Id: Copy + Eq + Hash>(&mut self, tape: &Tape<'_, Id>) {
        if tape.facts.levels.is_plain() && !self.has_a_turned_edge(tape) {
            return;
        }
        self.level_the_empty(tape);
        let (edges, content): (Vec<Piece>, Vec<Piece>) = std::mem::take(&mut self.pieces)
            .into_iter()
            .partition(|piece| edge_of(tape, piece).is_some());
        let levels = content.iter().map(|piece| piece.level).collect::<Vec<_>>();
        let mut content = content.into_iter().map(Some).collect::<Vec<_>>();
        self.pieces = bidi::visual_order(&levels)
            .into_iter()
            .filter_map(|index| content[index].take())
            .collect();
        self.insert_edges(tape, edges);
    }

    fn has_a_turned_edge<Id>(&self, tape: &Tape<'_, Id>) -> bool {
        self.pieces.iter().any(|piece| {
            edge_of(tape, piece).is_some_and(
                |edge| matches!(edge.kind, AtomKind::Edge { opening, left, .. } if opening != left),
            )
        })
    }

    fn level_the_empty<Id: Copy + Eq + Hash>(&mut self, tape: &Tape<'_, Id>) {
        let mut next = self.level_after(tape);
        for piece in self.pieces.iter_mut().rev() {
            match &piece.kind {
                PieceKind::Atom(atom) if !tape.atoms[*atom].is_atomic() => piece.level = next,
                _ => next = piece.level,
            }
        }
    }

    fn level_after<Id: Copy + Eq + Hash>(&self, tape: &Tape<'_, Id>) -> u8 {
        let levels = &tape.facts.levels;
        if self.line.ending != Ending::Soft {
            return levels.base;
        }
        tape.items(self.line.end, tape.end())
            .find_map(|item| match item {
                Item::Cluster(cluster) => {
                    Some(levels.at_text(tape.shaped.clusters[cluster].text_start()))
                },
                Item::Atom(atom) => match tape.atoms[atom].kind {
                    AtomKind::Atomic(ordinal) => Some(levels.at_atomic(ordinal)),
                    _ => None,
                },
            })
            .unwrap_or(levels.base)
    }

    fn insert_edges<Id: Copy + Eq + Hash>(&mut self, tape: &Tape<'_, Id>, edges: Vec<Piece>) {
        let mut edges = edges
            .into_iter()
            .filter_map(|piece| {
                let edge = edge_of(tape, &piece)?;
                let AtomKind::Edge { left, paint, .. } = edge.kind else {
                    return None;
                };
                Some((piece, edge, left, paint))
            })
            .collect::<Vec<_>>();
        edges.sort_by_key(|(_, edge, _, paint)| (Reverse(edge.owners.len()), !paint));
        for (piece, edge, left, _) in edges {
            let belongs = |piece: &Piece| match &piece.kind {
                PieceKind::Atom(atom) => {
                    let atom = &tape.atoms[*atom];
                    atom.owners.contains(&edge.source)
                        || (atom.source == edge.source && !atom.is_atomic())
                },
                PieceKind::Text { span, .. } => span
                    .is_some_and(|span| tape.paragraph.spans[span].owners.contains(&edge.source)),
            };
            let at = if left {
                self.pieces.iter().position(belongs).unwrap_or(0)
            } else {
                self.pieces
                    .iter()
                    .rposition(belongs)
                    .map_or(self.pieces.len(), |last| last + 1)
            };
            self.pieces.insert(at, piece);
        }
    }
}

fn edge_of<'a, Id>(tape: &Tape<'a, Id>, piece: &Piece) -> Option<&'a InlineAtom<Id>> {
    match piece.kind {
        PieceKind::Atom(atom) => {
            Some(&tape.atoms[atom]).filter(|atom| matches!(atom.kind, AtomKind::Edge { .. }))
        },
        PieceKind::Text { .. } => None,
    }
}
