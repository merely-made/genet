use super::paragraph::Paragraph;
use super::*;

impl TextSystem {
    pub(super) fn first_hanging_advance<Id>(
        &mut self,
        paragraph: &Paragraph<'_, Id>,
        atoms: &[InlineAtom<Id>],
    ) -> f32 {
        if !paragraph.style.hanging_punctuation.first {
            return 0.0;
        }
        let Some((index, character)) = paragraph
            .text
            .char_indices()
            .find(|(_, character)| !character.is_whitespace())
        else {
            return 0.0;
        };
        let blocked = atoms
            .iter()
            .any(|atom| atom.index <= index && atom.line_width.abs() > f32::EPSILON);
        if blocked || !is_opening_hanging_punctuation(character) {
            return 0.0;
        }
        let style = paragraph
            .spans
            .iter()
            .find(|span| span.range.contains(&index))
            .map_or(paragraph.style, |span| &span.style);
        self.character_advance(character, style)
    }
}

pub(super) fn is_opening_hanging_punctuation(character: char) -> bool {
    matches!(
        character,
        '\u{0022}'
            | '\u{0027}'
            | '\u{0028}'
            | '\u{005b}'
            | '\u{007b}'
            | '\u{00ab}'
            | '\u{2018}'
            | '\u{201b}'
            | '\u{201c}'
            | '\u{201f}'
            | '\u{2039}'
            | '\u{2045}'
            | '\u{207d}'
            | '\u{208d}'
            | '\u{2308}'
            | '\u{230a}'
            | '\u{2329}'
            | '\u{2768}'..='\u{2775}'
            | '\u{27c5}'
            | '\u{27e6}'..='\u{27ef}'
            | '\u{2983}'..='\u{2998}'
            | '\u{29d8}'..='\u{29db}'
            | '\u{29fc}'
            | '\u{2e02}'
            | '\u{2e04}'
            | '\u{2e09}'
            | '\u{2e0c}'
            | '\u{2e1c}'
            | '\u{2e20}'
            | '\u{2e22}'
            | '\u{2e24}'
            | '\u{2e26}'
            | '\u{2e28}'
            | '\u{2e42}'
            | '\u{3008}'
            | '\u{300a}'
            | '\u{300c}'
            | '\u{300e}'
            | '\u{3010}'
            | '\u{3014}'
            | '\u{3016}'
            | '\u{3018}'
            | '\u{301a}'
            | '\u{301d}'
            | '\u{fd3e}'
            | '\u{fe17}'
            | '\u{fe35}'
            | '\u{fe37}'
            | '\u{fe39}'
            | '\u{fe3b}'
            | '\u{fe3d}'
            | '\u{fe3f}'
            | '\u{fe41}'
            | '\u{fe43}'
            | '\u{fe47}'
            | '\u{fe59}'
            | '\u{fe5b}'
            | '\u{fe5d}'
            | '\u{ff08}'
            | '\u{ff3b}'
            | '\u{ff5b}'
            | '\u{ff5f}'
            | '\u{ff62}'
    )
}
