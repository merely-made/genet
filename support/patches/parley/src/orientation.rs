use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GraphemeClusterBreak, Script, VerticalOrientation};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextOrientation {
    #[default]
    Horizontal,
    Mixed,
    Upright,
    Sideways,
}

impl TextOrientation {
    pub fn uses_central_baseline(self) -> bool {
        matches!(self, Self::Mixed | Self::Upright)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlyphOrientation {
    #[default]
    Horizontal,
    Upright,
    Sideways,
}

pub(crate) fn char_orientation(
    policy: TextOrientation,
    ch: char,
    grapheme_cluster_break: GraphemeClusterBreak,
    script: Script,
) -> Option<GlyphOrientation> {
    if policy == TextOrientation::Horizontal {
        return Some(GlyphOrientation::Horizontal);
    }
    if follows_previous(ch, grapheme_cluster_break) {
        return None;
    }
    if matches!(script, Script::Mongolian | Script::PhagsPa) {
        return Some(GlyphOrientation::Sideways);
    }
    Some(match policy {
        TextOrientation::Horizontal => unreachable!(),
        TextOrientation::Upright => GlyphOrientation::Upright,
        TextOrientation::Sideways => GlyphOrientation::Sideways,
        TextOrientation::Mixed => {
            if CodePointMapData::<VerticalOrientation>::new().get(ch)
                == VerticalOrientation::Rotated
            {
                GlyphOrientation::Sideways
            } else {
                GlyphOrientation::Upright
            }
        },
    })
}

fn follows_previous(ch: char, grapheme_cluster_break: GraphemeClusterBreak) -> bool {
    matches!(
        grapheme_cluster_break,
        GraphemeClusterBreak::Extend
            | GraphemeClusterBreak::ZWJ
            | GraphemeClusterBreak::SpacingMark
    ) || CodePointMapData::<GeneralCategory>::new().get(ch) == GeneralCategory::Format
}

#[cfg(test)]
mod tests {
    use super::*;

    fn char_orientation(policy: TextOrientation, ch: char) -> Option<GlyphOrientation> {
        let gcb = CodePointMapData::<GraphemeClusterBreak>::new().get(ch);
        let script = CodePointMapData::<Script>::new().get(ch);
        super::char_orientation(policy, ch, gcb, script)
    }

    #[test]
    fn mixed_turns_latin_and_keeps_han_and_kana_upright() {
        let mixed = |ch| char_orientation(TextOrientation::Mixed, ch);
        assert_eq!(mixed('A'), Some(GlyphOrientation::Sideways));
        assert_eq!(mixed('1'), Some(GlyphOrientation::Sideways));
        assert_eq!(mixed('漢'), Some(GlyphOrientation::Upright));
        assert_eq!(mixed('\u{3001}'), Some(GlyphOrientation::Upright));
        assert_eq!(mixed('\u{3008}'), Some(GlyphOrientation::Upright));
        assert_eq!(mixed('\u{0301}'), None);
        assert_eq!(mixed('\u{200d}'), None);
        assert_eq!(mixed('\u{e0067}'), None);
        assert_eq!(mixed('\u{2060}'), None);
    }

    #[test]
    fn fixed_policies_ignore_vertical_orientation() {
        assert_eq!(
            char_orientation(TextOrientation::Upright, 'A'),
            Some(GlyphOrientation::Upright)
        );
        assert_eq!(
            char_orientation(TextOrientation::Sideways, '漢'),
            Some(GlyphOrientation::Sideways)
        );
        assert_eq!(
            char_orientation(TextOrientation::Upright, '\u{182e}'),
            Some(GlyphOrientation::Sideways)
        );
        assert_eq!(
            char_orientation(TextOrientation::Horizontal, '漢'),
            Some(GlyphOrientation::Horizontal)
        );
    }
}
