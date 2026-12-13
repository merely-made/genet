// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone)]
struct Unit {
    character: char,
    bytes: Range<usize>,
}

pub(crate) struct DisplayOffsets {
    units: Vec<(Range<usize>, Range<usize>)>,
    dom_len: usize,
}

impl DisplayOffsets {
    fn resolve(raw: &str, displayed: &str, style: &ComputedValues) -> Option<Self> {
        // The first space of a run depends on the preceding inline text.
        // The exact retained string selects the matching normalization.
        for predecessor in ["", "x", " ", "\n"] {
            let mut units = normalized_units(raw, predecessor, style.white_space_collapse);
            if style.hyphens == Hyphens::None {
                units.retain(|unit| unit.character != '\u{00ad}');
            }
            let normalized: String = units.iter().map(|unit| unit.character).collect();
            if transform_text(&normalized, style) != displayed {
                continue;
            }
            let mut word_start = true;
            let mut cursor = 0;
            let display_ranges = units
                .into_iter()
                .map(|unit| {
                    let count =
                        case_count(unit.character, style.text_transform.case, &mut word_start);
                    let end = displayed[cursor..]
                        .char_indices()
                        .nth(count)
                        .map_or(displayed.len(), |(offset, _)| cursor + offset);
                    let result = (cursor..end, unit.bytes);
                    cursor = end;
                    result
                })
                .collect();
            return Some(Self {
                units: display_ranges,
                dom_len: raw.len(),
            });
        }
        None
    }

    pub(crate) fn dom_offset(&self, display: usize) -> Option<usize> {
        let (range, source) = self.units.iter().find(|(range, _)| display <= range.end)?;
        Some(if display - range.start < range.end - display {
            source.start
        } else {
            source.end
        })
    }

    pub(crate) fn display_offset(&self, byte: usize) -> Option<usize> {
        if byte > self.dom_len {
            return None;
        }
        for (range, source) in &self.units {
            if byte <= source.start {
                return Some(range.start);
            }
            if byte <= source.end {
                return Some(range.end);
            }
        }
        self.units.last().map(|(range, _)| range.end)
    }
}

fn case_count(character: char, case: TextTransformCase, at_word_start: &mut bool) -> usize {
    match case {
        TextTransformCase::Uppercase => character.to_uppercase().count(),
        TextTransformCase::Lowercase => character.to_lowercase().count(),
        TextTransformCase::Capitalize => {
            let alphanumeric =
                character.is_alphanumeric() && !matches!(character, '\u{2460}'..='\u{24ff}');
            if alphanumeric {
                let count = if *at_word_start {
                    character.to_uppercase().count()
                } else {
                    1
                };
                *at_word_start = false;
                count
            } else {
                if !matches!(character, '\'' | '\u{2019}') {
                    *at_word_start = true;
                }
                1
            }
        },
        _ => 1,
    }
}

fn normalized_units(raw: &str, previous: &str, white_space: WhiteSpaceCollapse) -> Vec<Unit> {
    let mut source = raw
        .char_indices()
        .map(|(index, character)| Unit {
            character,
            bytes: index..index + character.len_utf8(),
        })
        .peekable();
    if matches!(
        white_space,
        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
    ) {
        return source.collect();
    }
    let mut output: Vec<Unit> = Vec::new();
    let preserve_breaks = white_space == WhiteSpaceCollapse::PreserveBreaks;
    while let Some(mut unit) = source.next() {
        if preserve_breaks && matches!(unit.character, '\n' | '\r' | '\u{000c}') {
            if unit.character == '\r' && source.peek().is_some_and(|next| next.character == '\n') {
                unit.bytes.end = source.next().unwrap().bytes.end;
            }
            unit.character = '\n';
            output.push(unit);
        } else if is_css_whitespace(unit.character) {
            while let Some(next) = source.peek() {
                if !is_css_whitespace(next.character)
                    || preserve_breaks && !matches!(next.character, ' ' | '\t')
                {
                    break;
                }
                unit.bytes.end = source.next().unwrap().bytes.end;
            }
            let after = output
                .last()
                .map(|last| last.character)
                .or_else(|| previous.chars().next_back());
            let before_break = source
                .peek()
                .is_some_and(|next| matches!(next.character, '\n' | '\r' | '\u{000c}'));
            let keep = if preserve_breaks {
                after.is_some_and(|character| character != '\n') && !before_break
            } else {
                !output.is_empty() || after.is_some_and(|character| !character.is_whitespace())
            };
            if keep {
                unit.character = ' ';
                output.push(unit);
            }
        } else {
            output.push(unit);
        }
    }
    output
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(crate) fn caret_rect<F>(
        &self,
        source: Id,
        offset: usize,
        mut transform: F,
    ) -> Option<TextRect>
    where
        F: FnMut(Id, Fragment) -> TextRect,
    {
        let offset = self
            .password_offsets
            .get(&source)
            .map_or(offset, |offsets| offsets.display_offset(offset, false));
        let cluster = self
            .text_clusters
            .iter()
            .filter(|cluster| cluster.source == source)
            // Distance from the offset to the cluster, zero when inside it.
            .min_by_key(|cluster| {
                cluster
                    .range
                    .start
                    .saturating_sub(offset)
                    .max(offset.saturating_sub(cluster.range.end))
            })?;
        let rect = transform(source, cluster.fragment);
        let length = cluster.range.end.saturating_sub(cluster.range.start);
        let fraction = if length == 0 {
            0.0
        } else {
            (offset.clamp(cluster.range.start, cluster.range.end) - cluster.range.start) as f32
                / length as f32
        };
        let fraction = if cluster.rtl {
            1.0 - fraction
        } else {
            fraction
        };
        Some(TextRect {
            x: rect.x + rect.width * fraction,
            y: rect.y,
            width: 1.0,
            height: rect.height,
        })
    }

    pub(crate) fn display_offsets(
        &self,
        source: Id,
        raw: &str,
        style: &ComputedValues,
    ) -> Option<DisplayOffsets> {
        DisplayOffsets::resolve(raw, self.text_values.get(&source)?, style)
    }

    pub(crate) fn authoring_position(
        &self,
        mut place: impl FnMut(Id) -> Option<([f32; 2], bool)>,
    ) -> Option<(Id, usize)> {
        let mut closest = None;
        for cluster in &self.text_clusters {
            let Some(([x, y], vertical)) = place(cluster.source) else {
                continue;
            };
            let Fragment {
                x: left,
                y: top,
                width,
                height,
            } = cluster.fragment;
            let (inline, block, start, line, extent, thickness) = if vertical {
                (y, x, top, left, height, width)
            } else {
                (x, y, left, top, width, height)
            };
            if thickness <= 0.0 || block < line || block >= line + thickness {
                continue;
            }
            let distance = (start - inline).max(inline - (start + extent)).max(0.0);
            if closest.is_none_or(|(best, _, _)| distance < best) {
                let leading = inline <= start + extent * 0.5;
                let byte = if leading != cluster.rtl {
                    cluster.range.start
                } else {
                    cluster.range.end
                };
                closest = Some((distance, cluster.source, byte));
            }
        }
        closest.map(|(_, source, display)| (source, display))
    }

    pub(crate) fn authoring_caret(
        &self,
        source: Id,
        offset: usize,
        vertical: bool,
    ) -> Option<[f32; 4]> {
        let cluster = self
            .text_clusters
            .iter()
            .filter(|cluster| cluster.source == source)
            .min_by_key(|cluster| {
                cluster
                    .range
                    .start
                    .saturating_sub(offset)
                    .max(offset.saturating_sub(cluster.range.end))
            })?;
        let span = cluster.range.end - cluster.range.start;
        let fraction = if span == 0 {
            0.0
        } else {
            (offset.clamp(cluster.range.start, cluster.range.end) - cluster.range.start) as f32
                / span as f32
        };
        let fraction = if cluster.rtl {
            1.0 - fraction
        } else {
            fraction
        };
        let Fragment {
            x,
            y,
            width,
            height,
        } = cluster.fragment;
        Some(if vertical {
            let line = y + height * fraction;
            [x, line, x + width, line + 1.0]
        } else {
            let line = x + width * fraction;
            [line, y, line + 1.0, y + height]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indented_transformed_display_tracks_expansions_and_hidden_bytes() {
        let mut style = ComputedValues::default();
        style.text_transform.case = TextTransformCase::Uppercase;
        style.hyphens = Hyphens::None;
        let dom = "  ß\u{00ad} a   b";
        let display = "SS A B";
        let map = DisplayOffsets::resolve(dom, display, &style).unwrap();
        for (offset, expected) in [(0, 2), (1, 4), (2, 4), (3, 7), (4, 8), (5, 11), (6, 12)] {
            assert_eq!(map.dom_offset(offset), Some(expected));
        }
        assert_eq!(map.display_offset(6), Some(2));
    }
}
