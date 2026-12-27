use super::paragraph::{EndOfLine, Paragraph, ParagraphFacts};
use super::shaped::ShapedText;
use super::*;

pub(super) struct Tape<'a, Id> {
    pub(super) paragraph: Paragraph<'a, Id>,
    pub(super) facts: &'a ParagraphFacts,
    pub(super) shaped: &'a ShapedText,
    pub(super) atoms: &'a [InlineAtom<Id>],
    pub(super) tab_stops: &'a [TabStop],
    pub(super) min_content: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Position {
    pub(super) cluster: usize,
    pub(super) atom: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Item {
    Cluster(usize),
    Atom(usize),
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct TabStop {
    pub(super) size: f32,
    pub(super) least: f32,
}

impl TabStop {
    pub(super) fn advance(self, x: f32) -> f32 {
        if self.size <= 0.0 {
            return 0.0;
        }
        let next = ((x / self.size).floor() + 1.0) * self.size - x;
        if next < self.least {
            next + self.size
        } else {
            next
        }
    }
}

impl Position {
    fn after(self, item: Item) -> Self {
        match item {
            Item::Cluster(cluster) => Self {
                cluster: cluster + 1,
                ..self
            },
            Item::Atom(atom) => Self {
                atom: atom + 1,
                ..self
            },
        }
    }
}

impl<Id: Copy + Eq + Hash> Tape<'_, Id> {
    pub(super) fn end(&self) -> Position {
        Position {
            cluster: self.shaped.clusters.len(),
            atom: self.atoms.len(),
        }
    }

    pub(super) fn item(&self, at: Position) -> Option<Item> {
        let cluster = self.shaped.clusters.get(at.cluster);
        let atom = self
            .atoms
            .get(at.atom)
            .filter(|atom| cluster.is_none_or(|cluster| atom.index <= cluster.text_start()));
        match (atom, cluster) {
            (Some(_), _) => Some(Item::Atom(at.atom)),
            (None, Some(_)) => Some(Item::Cluster(at.cluster)),
            (None, None) => None,
        }
    }

    pub(super) fn items(&self, from: Position, to: Position) -> impl Iterator<Item = Item> {
        let mut at = from;
        std::iter::from_fn(move || {
            let item = (at != to).then(|| self.item(at)).flatten()?;
            at = at.after(item);
            Some(item)
        })
    }

    pub(super) fn owners(&self, item: Item) -> &[Id] {
        match item {
            Item::Atom(atom) => &self.atoms[atom].owners,
            Item::Cluster(cluster) => self
                .paragraph
                .span_at(self.shaped.clusters[cluster].text_start())
                .map_or(&[], |span| &self.paragraph.spans[span].owners),
        }
    }

    pub(super) fn end_of_line(&self, cluster: usize) -> EndOfLine {
        self.facts.ends[self.shaped.clusters[cluster].text_start()]
    }

    pub(super) fn character(&self, cluster: usize) -> char {
        self.paragraph.text[self.shaped.clusters[cluster].text_start()..]
            .chars()
            .next()
            .unwrap_or_default()
    }

    pub(super) fn is_tab(&self, cluster: usize) -> bool {
        let start = self.shaped.clusters[cluster].text_start();
        !self.tab_stops.is_empty() && self.paragraph.text.as_bytes()[start] == b'\t'
    }

    pub(super) fn advance(&self, cluster: usize, x: f32) -> f32 {
        if self.end_of_line(cluster) == EndOfLine::Breaks {
            return 0.0;
        }
        let shaped = &self.shaped.clusters[cluster];
        if !self.is_tab(cluster) {
            return shaped.advance;
        }
        self.paragraph
            .span_at(shaped.text_start())
            .map_or(0.0, |span| self.tab_stops[span].advance(x))
    }
}
