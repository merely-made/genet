use super::opportunities::Opportunity;
use super::paragraph::EndOfLine;
use super::tape::{Item, Position, Tape};
use super::*;

pub(super) const LINE_FIT_TOLERANCE: f32 = 1.0 / 64.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Ending {
    Soft,
    Forced,
    Last,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Line {
    pub(super) start: Position,
    pub(super) end: Position,
    pub(super) ending: Ending,
}

#[derive(Clone, Copy)]
pub(super) struct LineIndent {
    pub(super) amount: f32,
    pub(super) each_line: bool,
    pub(super) hanging: bool,
}

impl LineIndent {
    pub(super) fn after(self, previous: Option<Ending>) -> f32 {
        let first = previous.is_none() || (self.each_line && previous == Some(Ending::Forced));
        if first ^ self.hanging {
            self.amount
        } else {
            0.0
        }
    }
}

struct Search {
    limit: f32,
    best: Option<Line>,
    regular: bool,
}

impl Search {
    fn offer(&mut self, opportunity: Opportunity, line: Line, extent: f32) -> Option<Line> {
        let regular = matches!(opportunity, Opportunity::Regular | Opportunity::Forced);
        if self.regular && !regular {
            return None;
        }
        if extent > self.limit {
            return Some(self.best.unwrap_or(line));
        }
        if opportunity == Opportunity::Forced {
            return Some(line);
        }
        self.best = Some(line);
        self.regular = regular;
        None
    }
}

#[derive(Default)]
struct Extent {
    advance: f32,
    fit: f32,
    spaced: bool,
}

impl Extent {
    fn content(&mut self, width: f32) {
        self.advance += width;
        self.fit = self.advance;
        self.spaced = false;
    }

    fn space(&mut self, width: f32) {
        self.advance += width;
        self.spaced = true;
    }

    fn edges<Id>(&mut self, atoms: &[InlineAtom<Id>]) {
        for atom in atoms {
            self.advance += atom.line_width;
            if !self.spaced {
                self.fit = self.advance;
            }
        }
    }
}

impl<Id: Copy + Eq + Hash> Tape<'_, Id> {
    pub(super) fn line_from(&self, start: Position, limit: f32, origin: f32) -> Line {
        let mut search = Search {
            limit: limit + LINE_FIT_TOLERANCE,
            best: None,
            regular: false,
        };
        let mut extent = Extent::default();
        let mut previous = None;
        let mut at = start;
        loop {
            let gap = at.atom;
            while let Some(Item::Atom(atom)) = self.item(at)
                && !self.atoms[atom].is_atomic()
            {
                at.atom += 1;
            }
            let next = self.item(at);
            let (opportunity, ending) = self.opportunity_between(previous, next);
            let cut = if opportunity == Opportunity::None || ending == Ending::Last {
                at.atom
            } else {
                self.cut(previous, gap..at.atom, next, ending == Ending::Forced)
            };
            extent.edges(&self.atoms[gap..cut]);
            let here = Line {
                start,
                end: Position {
                    cluster: at.cluster,
                    atom: cut,
                },
                ending,
            };
            if opportunity != Opportunity::None
                && let Some(line) = search.offer(opportunity, here, extent.fit)
            {
                return line;
            }
            extent.edges(&self.atoms[cut..at.atom]);
            match next {
                None => return here,
                Some(Item::Atom(atom)) => {
                    extent.content(self.atoms[atom].line_width);
                    at.atom += 1;
                },
                Some(Item::Cluster(cluster)) => {
                    let advance = self.advance(cluster, origin + extent.advance);
                    match self.end_of_line(cluster) {
                        EndOfLine::Stays => extent.content(advance),
                        EndOfLine::Breaks | EndOfLine::Passes => {},
                        _ => extent.space(advance),
                    }
                    at.cluster += 1;
                },
            }
            previous = next;
        }
    }

    fn opportunity_between(
        &self,
        previous: Option<Item>,
        next: Option<Item>,
    ) -> (Opportunity, Ending) {
        let opportunity = match (previous, next) {
            (None, Some(_)) => Opportunity::None,
            (Some(_), Some(Item::Cluster(cluster))) => {
                let cluster = &self.shaped.clusters[cluster];
                if cluster.joined {
                    Opportunity::None
                } else {
                    self.facts.before[cluster.text_start()]
                }
            },
            (Some(_), Some(Item::Atom(atom))) => match self.atoms[atom].kind {
                AtomKind::Atomic(ordinal) => self
                    .facts
                    .before_atomics
                    .get(ordinal)
                    .copied()
                    .unwrap_or_default(),
                _ => Opportunity::None,
            },
            (Some(_), None) if self.facts.before.last() == Some(&Opportunity::Forced) => {
                Opportunity::Forced
            },
            (_, None) => return (Opportunity::Forced, Ending::Last),
        };
        match opportunity {
            Opportunity::Forced => (opportunity, Ending::Forced),
            _ if self.min_content && self.sticks_together(previous, next) => {
                (Opportunity::None, Ending::Soft)
            },
            Opportunity::Anywhere if self.min_content => (Opportunity::Regular, Ending::Soft),
            Opportunity::BreakWord if self.min_content => (Opportunity::None, Ending::Soft),
            _ => (opportunity, Ending::Soft),
        }
    }

    fn sticks_together(&self, previous: Option<Item>, next: Option<Item>) -> bool {
        let sticks = |item| matches!(item, Some(Item::Atom(atom)) if self.atoms[atom].sticks);
        let ends_a_line = matches!(
            previous,
            Some(Item::Cluster(cluster)) if self.end_of_line(cluster) != EndOfLine::Stays
        );
        sticks(previous) || (sticks(next) && !ends_a_line)
    }

    fn cut(
        &self,
        previous: Option<Item>,
        gap: Range<usize>,
        next: Option<Item>,
        forced: bool,
    ) -> usize {
        if gap.is_empty() {
            return gap.end;
        }
        let around = |item: Option<Item>| (item.map_or(&[][..], |item| self.owners(item)), None);
        let mut gap = gap;
        let mut left = around(previous);
        let mut atoms = self.atoms[gap.clone()].iter();
        if let Some(space) = atoms.rposition(|atom| atom.kind == AtomKind::Space) {
            left = self.atoms[gap.start + space].elements_after();
            gap.start += space + 1;
        }
        let mut shallowest = usize::MAX;
        let mut cut = gap.end;
        for place in gap.start..=gap.end {
            let atom = (place < gap.end).then(|| &self.atoms[place]);
            let right = atom.map_or_else(|| around(next), InlineAtom::elements_before);
            let inside_one_element = place > gap.start
                && atom.is_some_and(|atom| self.atoms[place - 1].source == atom.source);
            let depth = if inside_one_element {
                self.atoms[place].owners.len() + 1
            } else {
                shared_elements(left, right)
            };
            if depth < shallowest || (depth == shallowest && !forced) {
                shallowest = depth;
                cut = place;
            }
            if let Some(atom) = atom {
                left = atom.elements_after();
            }
        }
        cut
    }
}

type Elements<'a, Id> = (&'a [Id], Option<Id>);

impl<Id: Copy> InlineAtom<Id> {
    pub(super) fn is_atomic(&self) -> bool {
        matches!(self.kind, AtomKind::Atomic(_))
    }

    fn elements_before(&self) -> Elements<'_, Id> {
        match self.kind {
            AtomKind::Edge { opening: true, .. } => (&self.owners, None),
            AtomKind::Edge { .. } | AtomKind::Empty => (&self.owners, Some(self.source)),
            AtomKind::Atomic(_) | AtomKind::Anchor | AtomKind::Space => (&self.owners, None),
        }
    }

    fn elements_after(&self) -> Elements<'_, Id> {
        match self.kind {
            AtomKind::Edge { opening: false, .. } => (&self.owners, None),
            AtomKind::Edge { .. } | AtomKind::Empty => (&self.owners, Some(self.source)),
            AtomKind::Atomic(_) | AtomKind::Anchor | AtomKind::Space => (&self.owners, None),
        }
    }
}

fn shared_elements<Id: Copy + Eq>(left: Elements<'_, Id>, right: Elements<'_, Id>) -> usize {
    let chain =
        |(owners, own): Elements<'_, Id>| owners.iter().copied().chain(own).collect::<Vec<_>>();
    chain(left)
        .iter()
        .zip(&chain(right))
        .take_while(|(left, right)| left == right)
        .count()
}
