// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph orientation for vertical typographic mode (genet patch).
//!
//! Lines stay one-dimensional: every run advances along the line's inline
//! axis. A run records whether its glyphs stand upright or lie sideways, and
//! the consumer maps line-relative coordinates to its physical axes.
//! CSS Writing Modes 4 section 5.1 and UAX #50.

use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GraphemeClusterBreak, Script, VerticalOrientation};

/// The text orientation policy of a span (CSS `text-orientation`, with the
/// writing mode folded in by the caller).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextOrientation {
    /// Horizontal typographic mode: glyphs are never turned.
    #[default]
    Horizontal,
    /// Vertical mode, `text-orientation: mixed`: Unicode Vertical_Orientation
    /// chooses per grapheme cluster.
    Mixed,
    /// Vertical mode, `text-orientation: upright`.
    Upright,
    /// Vertical mode, `text-orientation: sideways`, or a sideways writing mode.
    Sideways,
}

impl TextOrientation {
    /// Whether the dominant baseline of text in this policy is `central`.
    pub fn uses_central_baseline(self) -> bool {
        matches!(self, Self::Mixed | Self::Upright)
    }
}

/// How the glyphs of one shaped run sit on the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlyphOrientation {
    /// Horizontal text.
    #[default]
    Horizontal,
    /// Glyphs shaped top to bottom and drawn unrotated.
    Upright,
    /// Glyphs shaped horizontally and drawn turned with the line.
    Sideways,
}

/// The orientation of the cluster that starts with `ch`, or `None` when `ch`
/// follows the orientation before it (cluster extenders and invisible format
/// characters).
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
    // Mongolian and Phags-pa fonts draw their glyphs for rotation: they lie
    // sideways under every vertical policy.
    if matches!(script, Script::Mongolian | Script::PhagsPa) {
        return Some(GlyphOrientation::Sideways);
    }
    Some(match policy {
        TextOrientation::Horizontal => unreachable!(),
        TextOrientation::Upright => GlyphOrientation::Upright,
        TextOrientation::Sideways => GlyphOrientation::Sideways,
        // Tu and Tr count as upright; HarfRust's `vert` feature and its
        // Unicode vertical-form fallback choose the glyph.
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
        // U+3001 IDEOGRAPHIC COMMA is Tu.
        assert_eq!(mixed('\u{3001}'), Some(GlyphOrientation::Upright));
        // U+3008 LEFT ANGLE BRACKET is Tr.
        assert_eq!(mixed('\u{3008}'), Some(GlyphOrientation::Upright));
        // A combining mark follows its base.
        assert_eq!(mixed('\u{0301}'), None);
        assert_eq!(mixed('\u{200d}'), None);
        // Emoji tag characters and word joiners follow their base.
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
