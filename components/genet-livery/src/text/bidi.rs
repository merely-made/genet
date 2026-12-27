use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};

use super::paragraph::{AtomicPlace, Content, Paragraph};
use super::shape_style::text_orientation;
use super::*;

#[derive(Debug)]
pub(super) struct Levels {
    pub(super) base: u8,
    text: Vec<u8>,
    atomics: Vec<u8>,
}

impl Levels {
    pub(super) fn of<Id: Copy + Eq + Hash>(
        paragraph: &Paragraph<'_, Id>,
        atomics: &[AtomicPlace<'_, Id>],
    ) -> Self {
        let base = u8::from(paragraph.style.direction == Direction::Rtl);
        let mut levels = Self {
            base,
            text: Vec::new(),
            atomics: Vec::new(),
        };
        if base == 0 && !paragraph.text.chars().any(turns_right_to_left) {
            return levels;
        }
        let contents = paragraph
            .contents(atomics)
            .map(|(index, content)| match content {
                Content::Atomic(_) => (None, '\u{fffc}'),
                Content::Character(character, span) => {
                    (Some(index), left_to_right_if_upright(character, span))
                },
            })
            .collect::<Vec<_>>();
        let text = contents
            .iter()
            .map(|(_, character)| character)
            .collect::<String>();
        let info = BidiInfo::new(&text, Level::new(base).ok());
        levels.text = vec![base; paragraph.text.len() + 1];
        levels.atomics = vec![base; atomics.len()];
        let mut at = text.len();
        let mut atomic = atomics.len();
        let mut next = base;
        let mut before_separator = false;
        for (index, character) in contents.iter().rev() {
            at -= character.len_utf8();
            let level = match info.original_classes[at] {
                BidiClass::B | BidiClass::S => {
                    before_separator = true;
                    base
                },
                class if before_separator && is_white_space_or_format(class) => base,
                BidiClass::LRE | BidiClass::RLE | BidiClass::LRO | BidiClass::RLO => next,
                _ => {
                    before_separator = false;
                    info.levels[at].number()
                },
            };
            if let Some(index) = index {
                levels.text[*index] = level;
            } else {
                atomic -= 1;
                levels.atomics[atomic] = level;
            }
            next = level;
        }
        levels
    }

    pub(super) fn is_plain(&self) -> bool {
        self.text.is_empty()
    }

    pub(super) fn at_text(&self, index: usize) -> u8 {
        self.text.get(index).copied().unwrap_or(self.base)
    }

    pub(super) fn at_atomic(&self, ordinal: usize) -> u8 {
        self.atomics.get(ordinal).copied().unwrap_or(self.base)
    }
}

pub(super) fn is_trailing_white_space(character: char) -> bool {
    matches!(bidi_class(character), BidiClass::B | BidiClass::S)
        || is_white_space_or_format(bidi_class(character))
}

pub(super) fn visual_order(levels: &[u8]) -> Vec<usize> {
    let mut order = (0..levels.len()).collect::<Vec<_>>();
    let highest = levels.iter().copied().max().unwrap_or(0);
    let lowest_odd = levels
        .iter()
        .copied()
        .filter(|level| level % 2 == 1)
        .min()
        .unwrap_or(u8::MAX);
    for level in (lowest_odd..=highest).rev() {
        let mut start = 0;
        while start < order.len() {
            let run = order[start..]
                .iter()
                .take_while(|index| levels[**index] >= level)
                .count();
            order[start..start + run].reverse();
            start += run + 1;
        }
    }
    order
}

fn turns_right_to_left(character: char) -> bool {
    character >= '\u{0590}'
        && matches!(
            bidi_class(character),
            BidiClass::R
                | BidiClass::AL
                | BidiClass::RLE
                | BidiClass::RLO
                | BidiClass::RLI
                | BidiClass::FSI
        )
}

fn is_white_space_or_format(class: BidiClass) -> bool {
    matches!(
        class,
        BidiClass::WS
            | BidiClass::BN
            | BidiClass::FSI
            | BidiClass::LRI
            | BidiClass::RLI
            | BidiClass::PDI
            | BidiClass::PDF
            | BidiClass::LRE
            | BidiClass::RLE
            | BidiClass::LRO
            | BidiClass::RLO
    )
}

fn left_to_right_if_upright<Id>(character: char, span: Option<&SourceSpan<Id>>) -> char {
    let upright =
        span.is_some_and(|span| text_orientation(&span.style) == parley::TextOrientation::Upright);
    if upright
        && !matches!(
            bidi_class(character),
            BidiClass::B | BidiClass::S | BidiClass::WS
        )
    {
        'x'
    } else {
        character
    }
}

#[cfg(test)]
mod tests;
