use std::sync::{Mutex, PoisonError};

use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GeneralCategoryGroup, LineBreak, Script},
};
use icu_segmenter::{
    GraphemeClusterSegmenter, LineSegmenter,
    options::{LineBreakOptions, LineBreakStrictness, LineBreakWordOption},
};

use super::paragraph::{
    AtomicPlace, Content, EndOfLine, Paragraph, ZERO_WIDTH_SPACE, is_other_space_separator,
};
use super::*;

const OBJECT_REPLACEMENT: char = '\u{fffc}';
const ZERO_WIDTH_JOINER: char = '\u{200d}';

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Opportunity {
    #[default]
    None,
    BreakWord,
    Anywhere,
    Regular,
    Forced,
}

impl Opportunity {
    fn emergency(style: &ComputedValues) -> Self {
        match (style.word_break, style.overflow_wrap) {
            (CssWordBreak::BreakWord, _) | (_, CssOverflowWrap::Anywhere) => Self::Anywhere,
            (_, CssOverflowWrap::BreakWord) => Self::BreakWord,
            (_, CssOverflowWrap::Normal) => Self::None,
        }
    }
}

pub(super) fn opportunities<Id: Copy + Eq + Hash>(
    paragraph: &Paragraph<'_, Id>,
    atomics: &[AtomicPlace<'_, Id>],
    wraps_after_space: &[usize],
    segments_of_text: &Mutex<Segments>,
) -> (Vec<Opportunity>, Vec<Opportunity>) {
    let marked = with_object_replacements(paragraph, atomics);
    let mut own = Segments::default();
    let mut kept = atomics.is_empty().then(|| {
        segments_of_text
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    });
    let mut candidates = Candidates {
        text: &marked,
        segments: kept.as_deref_mut().unwrap_or(&mut own),
    };
    let mut before = vec![Opportunity::None; paragraph.text.len() + 1];
    let mut before_atomics = Vec::with_capacity(atomics.len());
    let mut previous = None;
    let mut at = 0;
    for (index, content) in paragraph.contents(atomics) {
        let gap = previous.as_ref().map_or(Opportunity::None, |previous| {
            let wraps = matches!(previous, Content::Character(..))
                && wraps_after_space.binary_search(&index).is_ok();
            paragraph.opportunity(previous, &content, at, wraps, &mut candidates)
        });
        match content {
            Content::Character(character, _) => {
                before[index] = gap;
                at += character.len_utf8();
            },
            Content::Atomic(_) => {
                before_atomics.push(gap);
                at += OBJECT_REPLACEMENT.len_utf8();
            },
        }
        previous = Some(content);
    }
    if matches!(previous, Some(Content::Character(character, _)) if is_forced_break(character)) {
        before[paragraph.text.len()] = Opportunity::Forced;
    }
    (before, before_atomics)
}

impl<Id: Copy + Eq + Hash> Paragraph<'_, Id> {
    fn opportunity(
        &self,
        left: &Content<'_, Id>,
        right: &Content<'_, Id>,
        at: usize,
        wraps_after_space: bool,
        candidates: &mut Candidates<'_>,
    ) -> Opportunity {
        if let Content::Character(character, _) = left
            && is_forced_break(*character)
        {
            return Opportunity::Forced;
        }
        if let Content::Character(character, span) = right
            && EndOfLine::of(*character, self.style_of(*span)) != EndOfLine::Stays
        {
            return Opportunity::None;
        }
        if let Content::Character(_, Some(span)) = left
            && matches!(span.kind, SpanKind::Opportunity(_))
        {
            return Opportunity::Regular;
        }
        let style = self.boundary_style(left, right);
        if style.text_wrap_mode != TextWrapMode::Wrap && !wraps_after_space {
            return Opportunity::None;
        }
        if let Content::Character(character, span) = left
            && self.style_of(*span).white_space_collapse == WhiteSpaceCollapse::BreakSpaces
            && (matches!(character, ' ' | '\t') || is_other_space_separator(*character))
            && !glues(*character)
        {
            return Opportunity::Regular;
        }
        match (left, right) {
            (Content::Character(..), Content::Character(..)) => candidates.opportunity(at, style),
            (Content::Character(character, _), Content::Atomic(_))
            | (Content::Atomic(_), Content::Character(character, _))
                if style.line_break != CssLineBreak::Anywhere && glues(*character) =>
            {
                Opportunity::emergency(style)
            },
            _ => Opportunity::Regular,
        }
    }

    fn style_of<'b>(&'b self, span: Option<&'b SourceSpan<Id>>) -> &'b ComputedValues {
        span.map_or(self.style, |span| &span.style)
    }

    fn boundary_style<'b>(
        &'b self,
        left: &Content<'b, Id>,
        right: &Content<'b, Id>,
    ) -> &'b ComputedValues {
        if let Content::Character(character, Some(span)) = left {
            let same_span = matches!(
                right,
                Content::Character(_, Some(next)) if std::ptr::eq(*span, *next)
            );
            if same_span || EndOfLine::of(*character, &span.style) == EndOfLine::Vanishes {
                return &span.style;
            }
        }
        self.common_style(left.owners(), right.owners())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Words {
    Normal,
    BreakAll,
    KeepHangul,
}

#[derive(Debug, Default)]
pub(super) struct Segments {
    graphemes: Option<Vec<bool>>,
    complex: Option<Vec<bool>>,
    lines: Vec<(LineBreakStrictness, Words, Vec<bool>)>,
}

struct Candidates<'a> {
    text: &'a str,
    segments: &'a mut Segments,
}

impl Candidates<'_> {
    fn opportunity(&mut self, at: usize, style: &ComputedValues) -> Opportunity {
        if style.line_break == CssLineBreak::Anywhere {
            return if self.starts_grapheme(at) {
                Opportunity::Regular
            } else {
                Opportunity::None
            };
        }
        if self.breaks_line(at, style) {
            return Opportunity::Regular;
        }
        match Opportunity::emergency(style) {
            Opportunity::None => Opportunity::None,
            emergency if self.starts_grapheme(at) => emergency,
            _ => Opportunity::None,
        }
    }

    fn starts_grapheme(&mut self, at: usize) -> bool {
        self.segments.graphemes.get_or_insert_with(|| {
            marks(
                self.text,
                GraphemeClusterSegmenter::new().segment_str(self.text),
            )
        })[at]
    }

    fn breaks_line(&mut self, at: usize, style: &ComputedValues) -> bool {
        let strictness = match style.line_break {
            CssLineBreak::Loose => LineBreakStrictness::Loose,
            CssLineBreak::Strict => LineBreakStrictness::Strict,
            _ => LineBreakStrictness::Normal,
        };
        let words = match style.word_break {
            CssWordBreak::BreakAll => Words::BreakAll,
            CssWordBreak::KeepHangul => Words::KeepHangul,
            _ => Words::Normal,
        };
        let is_marked = self.is_marked(at, strictness, words)
            || (style.word_break != CssWordBreak::Manual && self.breaks_a_complex_script(at));
        is_marked && !(style.word_break == CssWordBreak::KeepAll && self.is_between_letters(at))
    }

    fn breaks_a_complex_script(&mut self, at: usize) -> bool {
        let breaks = || marks(self.text, complex_script_breaks(self.text).into_iter());
        self.segments.complex.get_or_insert_with(breaks)[at]
    }

    fn is_between_letters(&mut self, at: usize) -> bool {
        let unit = (0..at).rev().find(|index| self.starts_grapheme(*index));
        let letter_at = |index: usize| {
            self.text[index..]
                .chars()
                .next()
                .is_some_and(breaks_like_a_letter)
        };
        unit.is_some_and(letter_at) && letter_at(at)
    }

    fn is_marked(&mut self, at: usize, strictness: LineBreakStrictness, words: Words) -> bool {
        let mut known = self.segments.lines.iter();
        if let Some((_, _, breaks)) =
            known.find(|(known, option, _)| *known == strictness && *option == words)
        {
            return breaks[at];
        }
        let mut options = LineBreakOptions::default();
        options.strictness = Some(strictness);
        options.word_option = (words == Words::BreakAll).then_some(LineBreakWordOption::BreakAll);
        let text = with_letters(self.text, words == Words::KeepHangul);
        let mut breaks = marks(
            &text,
            LineSegmenter::new_for_non_complex_scripts(options).segment_str(&text),
        );
        for (index, joiner) in self.text.match_indices(ZERO_WIDTH_JOINER) {
            breaks[index + joiner.len()] = false;
        }
        let found = breaks[at];
        self.segments.lines.push((strictness, words, breaks));
        found
    }
}

fn extends_a_letter(character: char) -> bool {
    matches!(
        CodePointMapData::<LineBreak>::new().get(character),
        LineBreak::CombiningMark | LineBreak::ZWJ
    )
}

pub(super) fn marks_after_spaces(text: &str) -> impl Iterator<Item = usize> {
    let searched = if text.is_ascii() { "" } else { text };
    searched
        .match_indices(' ')
        .map(|(space, _)| space + 1)
        .filter(|&next| text[next..].starts_with(extends_a_letter))
}

fn with_letters(text: &str, for_hangul: bool) -> Cow<'_, str> {
    let script = CodePointMapData::<Script>::new();
    let acts_as_a_letter = |before, character| {
        (matches!(before, ' ' | ZERO_WIDTH_SPACE) && extends_a_letter(character))
            || (for_hangul && script.get(character) == Script::Hangul)
    };
    let mut before = '\n';
    let mut pairs = text.chars().map(|character| {
        let pair = (before, character);
        before = character;
        pair
    });
    if text.is_ascii() || !pairs.any(|(before, character)| acts_as_a_letter(before, character)) {
        return Cow::Borrowed(text);
    }
    let mut before = '\n';
    let letters = text.chars().map(|character| {
        let is_letter = acts_as_a_letter(before, character);
        before = character;
        match character.len_utf8() {
            _ if !is_letter => character,
            2 => '\u{c0}',
            3 => '\u{1e00}',
            _ => '\u{10400}',
        }
    });
    Cow::Owned(letters.collect())
}

fn marks(text: &str, boundaries: impl Iterator<Item = usize>) -> Vec<bool> {
    let mut marks = vec![false; text.len() + 1];
    for boundary in boundaries {
        marks[boundary] = true;
    }
    marks
}

fn with_object_replacements<'a, Id: Copy + Eq + Hash>(
    paragraph: &Paragraph<'a, Id>,
    atomics: &[AtomicPlace<'_, Id>],
) -> Cow<'a, str> {
    if atomics.is_empty() {
        return Cow::Borrowed(paragraph.text);
    }
    Cow::Owned(
        paragraph
            .contents(atomics)
            .map(|(_, content)| match content {
                Content::Character(character, _) => character,
                Content::Atomic(_) => OBJECT_REPLACEMENT,
            })
            .collect(),
    )
}

fn is_letter_or_number(character: char) -> bool {
    let category = CodePointMapData::<GeneralCategory>::new().get(character);
    GeneralCategoryGroup::Letter.contains(category)
        || GeneralCategoryGroup::Number.contains(category)
}

fn breaks_like_a_letter(character: char) -> bool {
    is_letter_or_number(character)
        || matches!(
            CodePointMapData::<LineBreak>::new().get(character),
            LineBreak::Numeric
                | LineBreak::Alphabetic
                | LineBreak::Ambiguous
                | LineBreak::Ideographic
        )
}

fn complex_script_breaks(text: &str) -> Vec<usize> {
    let line_break = CodePointMapData::<LineBreak>::new();
    let is_complex = |character| line_break.get(character) == LineBreak::ComplexContext;
    if text.is_ascii() || !text.chars().any(is_complex) {
        return Vec::new();
    }
    let is_complex_letter = |unit: &str| {
        unit.chars()
            .find(|character| is_letter_or_number(*character))
            .is_some_and(is_complex)
    };
    let graphemes = GraphemeClusterSegmenter::new()
        .segment_str(text)
        .collect::<Vec<_>>();
    graphemes
        .windows(3)
        .filter(|units| {
            is_complex_letter(&text[units[0]..units[1]])
                && is_complex_letter(&text[units[1]..units[2]])
        })
        .map(|units| units[1])
        .collect()
}

pub(super) fn is_forced_break(character: char) -> bool {
    matches!(
        character,
        '\n' | '\u{000b}' | '\u{000c}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

fn glues(character: char) -> bool {
    character != '\u{00a0}'
        && matches!(
            CodePointMapData::<LineBreak>::new().get(character),
            LineBreak::Glue
                | LineBreak::WordJoiner
                | LineBreak::ZWJ
                | LineBreak::MandatoryBreak
                | LineBreak::NextLine
        )
}

#[cfg(test)]
mod tests;
