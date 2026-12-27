use super::breaker::{Ending, Line};
use super::paragraph::EndOfLine;
use super::tape::{Item, Tape};
use super::*;

pub(super) struct LineEnds {
    pub(super) dropped_from: usize,
    pub(super) hangs_from: usize,
    pub(super) hanging: f32,
    pub(super) hanging_if_needed: f32,
}

impl LineEnds {
    pub(super) fn of<Id: Copy + Eq + Hash>(
        tape: &Tape<'_, Id>,
        line: Line,
        items: &[Item],
        advances: &[f32],
    ) -> Self {
        let mut ends = Self {
            dropped_from: line.end.cluster,
            hangs_from: line.end.cluster,
            hanging: 0.0,
            hanging_if_needed: 0.0,
        };
        let mut behind_an_edge = false;
        let mut is_sure = line.ending == Ending::Soft;
        for item in items.iter().rev() {
            let cluster = match *item {
                Item::Cluster(cluster) => cluster,
                Item::Atom(atom) => match tape.atoms[atom].kind {
                    AtomKind::Atomic(_) => break,
                    AtomKind::Edge { .. } => {
                        behind_an_edge = true;
                        continue;
                    },
                    AtomKind::Empty | AtomKind::Anchor | AtomKind::Space => continue,
                },
            };
            let advance = advances[cluster - line.start.cluster];
            match tape.end_of_line(cluster) {
                EndOfLine::Breaks | EndOfLine::Passes => {},
                EndOfLine::Vanishes if !ends.any_hangs() => {
                    ends.dropped_from = cluster;
                    ends.hangs_from = cluster;
                },
                EndOfLine::Stays => break,
                _ if behind_an_edge => break,
                EndOfLine::HangsIfNeeded if !is_sure => {
                    ends.hangs_from = cluster;
                    ends.hanging_if_needed += advance;
                },
                kind => {
                    ends.hangs_from = cluster;
                    ends.hanging += advance;
                    is_sure |= kind == EndOfLine::Hangs;
                },
            }
        }
        ends
    }

    pub(super) fn any_hangs(&self) -> bool {
        self.hangs_from < self.dropped_from
    }
}
