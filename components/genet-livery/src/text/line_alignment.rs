use super::bidi::is_trailing_white_space;
use super::breaker::Ending;
use super::line_content::{LineContent, PieceKind};
use super::shaped::is_invisible_format;
use super::tape::Tape;
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy)]
pub(super) struct TextAlignment {
    every: Align,
    last: Align,
    start: Align,
    justify: TextJustify,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Expands {
    No,
    After,
    Around,
}

impl TextAlignment {
    pub(super) fn of(style: &ComputedValues) -> Self {
        let (start, end) = match style.direction {
            Direction::Ltr => (Align::Left, Align::Right),
            Direction::Rtl => (Align::Right, Align::Left),
        };
        let every = match style.text_align {
            TextAlign::Start => start,
            TextAlign::End => end,
            TextAlign::Left => Align::Left,
            TextAlign::Right => Align::Right,
            TextAlign::Center => Align::Center,
            TextAlign::Justify | TextAlign::JustifyAll => Align::Justify,
        };
        let last = match style.text_align_last {
            _ if style.text_align == TextAlign::JustifyAll => Align::Justify,
            TextAlignLast::Auto if every == Align::Justify => start,
            TextAlignLast::Auto => every,
            TextAlignLast::Start => start,
            TextAlignLast::End => end,
            TextAlignLast::Left => Align::Left,
            TextAlignLast::Right => Align::Right,
            TextAlignLast::Center => Align::Center,
            TextAlignLast::Justify => Align::Justify,
        };
        Self {
            every,
            last,
            start,
            justify: style.text_justify,
        }
    }

    pub(super) fn place<Id: Copy + Eq + Hash>(
        self,
        tape: &Tape<'_, Id>,
        content: &mut LineContent,
        available: f32,
    ) -> f32 {
        let rtl = self.start == Align::Right;
        let room = available - content.width;
        let counted = content.ends.hanging_if_needed.min(room.max(0.0));
        let overhang = content.ends.hanging + content.ends.hanging_if_needed - counted;
        let free = room - counted;
        let shift = if !free.is_finite() {
            0.0
        } else if free <= 0.0 {
            if rtl { free } else { 0.0 }
        } else {
            self.shift(tape, content, free)
        };
        if rtl { shift - overhang } else { shift }
    }

    fn shift<Id: Copy + Eq + Hash>(
        self,
        tape: &Tape<'_, Id>,
        content: &mut LineContent,
        free: f32,
    ) -> f32 {
        let mut align = if content.line.ending == Ending::Soft {
            self.every
        } else {
            self.last
        };
        if align == Align::Justify {
            if self.justify_line(tape, content, free) {
                return 0.0;
            }
            align = if self.last == Align::Justify {
                self.start
            } else {
                self.last
            };
        }
        match align {
            Align::Left | Align::Justify => 0.0,
            Align::Center => free / 2.0,
            Align::Right => free,
        }
    }

    fn justify_line<Id: Copy + Eq + Hash>(
        self,
        tape: &Tape<'_, Id>,
        content: &mut LineContent,
        free: f32,
    ) -> bool {
        let mut expansions: Vec<(usize, bool, bool)> = Vec::new();
        let mut after_one = true;
        let mut before_trailing_spaces = (0, true);
        for piece in &content.pieces {
            let clusters = match &piece.kind {
                PieceKind::Text { clusters, .. } => clusters.clone(),
                PieceKind::Atom(atom) => {
                    if tape.atoms[*atom].is_atomic() {
                        after_one = false;
                        before_trailing_spaces = (expansions.len(), after_one);
                    }
                    continue;
                },
            };
            for cluster in clusters {
                if cluster >= content.ends.hangs_from {
                    break;
                }
                if tape.is_tab(cluster) {
                    expansions.clear();
                    after_one = true;
                    before_trailing_spaces = (0, true);
                    continue;
                }
                let character = tape.character(cluster);
                if tape.shaped.clusters[cluster].joined || is_invisible_format(character) {
                    continue;
                }
                let expands = self.expands(character);
                if expands != Expands::No {
                    expansions.push((cluster, expands == Expands::Around && !after_one, true));
                }
                after_one = expands != Expands::No;
                if !is_trailing_white_space(character) {
                    before_trailing_spaces = (expansions.len(), after_one);
                }
            }
        }
        let (count, after_one) = before_trailing_spaces;
        expansions.truncate(count);
        if after_one && let Some((_, _, after)) = expansions.last_mut() {
            *after = false;
        }
        let count = expansions
            .iter()
            .map(|(_, before, after)| usize::from(*before) + usize::from(*after))
            .sum::<usize>();
        if count == 0 {
            return false;
        }
        let share = free / count as f32;
        let of = |expands: bool| if expands { share } else { 0.0 };
        let levels = &tape.facts.levels;
        content.expand(expansions.into_iter().map(|(cluster, before, after)| {
            let start = tape.shaped.clusters[cluster].text_start();
            if levels.at_text(start) % 2 == 1 {
                (cluster, of(after), of(before))
            } else {
                (cluster, of(before), of(after))
            }
        }));
        true
    }

    fn expands(self, character: char) -> Expands {
        match self.justify {
            TextJustify::None => Expands::No,
            _ if is_word_separator(character) => Expands::After,
            TextJustify::InterWord => Expands::No,
            TextJustify::InterCharacter | TextJustify::Distribute => Expands::After,
            TextJustify::Auto if is_ideograph_or_symbol(character) => Expands::Around,
            TextJustify::Auto => Expands::No,
        }
    }
}

fn is_word_separator(character: char) -> bool {
    matches!(
        character,
        ' ' | '\u{00a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{1091f}'
    )
}

fn is_ideograph_or_symbol(character: char) -> bool {
    matches!(
        character,
        '\u{2e80}'..='\u{2fdf}'
            | '\u{2ff0}'..='\u{312f}'
            | '\u{3190}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{fe30}'..='\u{fe4f}'
            | '\u{ff00}'..='\u{ffef}'
            | '\u{20000}'..='\u{3ffff}'
    )
}
