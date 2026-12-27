use super::bidi::Levels;
use super::opportunities::{Opportunity, Segments, opportunities};
use super::*;
use std::sync::Mutex;

pub(super) const ZERO_WIDTH_SPACE: char = '\u{200b}';

#[derive(Clone, Copy)]
pub(super) struct Paragraph<'a, Id> {
    pub(super) text: &'a str,
    pub(super) spans: &'a [SourceSpan<Id>],
    pub(super) inline_styles: &'a HashMap<Id, ComputedValues>,
    pub(super) style: &'a ComputedValues,
    pub(super) quirks: bool,
}

#[derive(Clone, Copy)]
pub(super) struct AtomicPlace<'a, Id> {
    pub(super) index: usize,
    pub(super) owners: &'a [Id],
}

pub(super) enum Content<'a, Id> {
    Character(char, Option<&'a SourceSpan<Id>>),
    Atomic(&'a [Id]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EndOfLine {
    Stays,
    Passes,
    Breaks,
    Vanishes,
    Hangs,
    HangsIfNeeded,
}

#[derive(Debug)]
pub(super) struct ParagraphFacts {
    pub(super) before: Vec<Opportunity>,
    pub(super) before_atomics: Vec<Opportunity>,
    pub(super) ends: Vec<EndOfLine>,
    pub(super) levels: Levels,
}

impl<'a, Id> Content<'a, Id> {
    pub(super) fn owners(&self) -> &'a [Id] {
        match self {
            Self::Character(_, span) => span.map_or(&[], |span| &span.owners),
            Self::Atomic(owners) => owners,
        }
    }
}

impl EndOfLine {
    pub(super) fn of(character: char, style: &ComputedValues) -> Self {
        if matches!(character, '\n' | '\u{2028}' | '\u{2029}') {
            return Self::Breaks;
        }
        if character == ZERO_WIDTH_SPACE {
            return Self::Passes;
        }
        if !matches!(character, ' ' | '\t') && !is_other_space_separator(character) {
            return Self::Stays;
        }
        match style.white_space_collapse {
            WhiteSpaceCollapse::BreakSpaces => Self::Stays,
            WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::PreserveSpaces => {
                if style.text_wrap_mode == TextWrapMode::Wrap {
                    Self::HangsIfNeeded
                } else {
                    Self::Stays
                }
            },
            _ if matches!(character, ' ' | '\t' | '\u{1680}') => Self::Vanishes,
            _ => Self::Hangs,
        }
    }
}

impl<'a, Id: Copy + Eq + Hash> Paragraph<'a, Id> {
    pub(super) fn facts(
        &self,
        atomics: &[AtomicPlace<'_, Id>],
        wraps_after_space: &[usize],
        segments_of_text: &Mutex<Segments>,
    ) -> ParagraphFacts {
        let (before, before_atomics) =
            opportunities(self, atomics, wraps_after_space, segments_of_text);
        let mut ends = vec![EndOfLine::Stays; self.text.len()];
        for (index, content) in self.contents(&[]) {
            if let Content::Character(character, span) = content {
                ends[index] = EndOfLine::of(character, span.map_or(self.style, |span| &span.style));
            }
        }
        ParagraphFacts {
            before,
            before_atomics,
            ends,
            levels: Levels::of(self, atomics),
        }
    }

    pub(super) fn contents<'b>(
        &'b self,
        atomics: &'b [AtomicPlace<'b, Id>],
    ) -> impl Iterator<Item = (usize, Content<'b, Id>)> {
        let mut characters = self.text.char_indices().peekable();
        let mut atomics = atomics.iter().peekable();
        let mut span = 0;
        std::iter::from_fn(move || {
            let next = characters
                .peek()
                .map_or(self.text.len(), |(index, _)| *index);
            if let Some(atomic) = atomics.next_if(|atomic| atomic.index <= next) {
                return Some((next, Content::Atomic(atomic.owners)));
            }
            let (index, character) = characters.next()?;
            while (self.spans.get(span)).is_some_and(|span| span.range.end <= index) {
                span += 1;
            }
            let span = (self.spans.get(span)).filter(|span| span.range.start <= index);
            Some((index, Content::Character(character, span)))
        })
    }

    pub(super) fn span_at(&self, index: usize) -> Option<usize> {
        let span = self.spans.partition_point(|span| span.range.end <= index);
        (self.spans.get(span))
            .is_some_and(|span| span.range.start <= index)
            .then_some(span)
    }

    pub(super) fn common_style(&self, left: &[Id], right: &[Id]) -> &'a ComputedValues {
        left.iter()
            .zip(right)
            .take_while(|(left, right)| left == right)
            .filter_map(|(id, _)| self.inline_styles.get(id))
            .last()
            .unwrap_or(self.style)
    }
}

pub(super) fn is_other_space_separator(character: char) -> bool {
    matches!(
        character,
        '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}
