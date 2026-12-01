// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GeneralCategoryGroup},
};
use icu_segmenter::GraphemeClusterSegmenter;

use super::{prepared::GeometryEvent, *};
use buckram::{AnonymousBoxKind, FloatSide, PseudoElement};

impl prepared::PreparedInlineGroup {
    pub(super) fn style_first_letter<Id: Copy + Eq + Hash>(
        &mut self,
        styles: &StylePlane<Id>,
        boxes: &CssBoxTree<Id>,
        roots: &[BoxId],
    ) {
        let Some(container) = roots.first().and_then(|root| boxes[*root].parent()) else {
            return;
        };
        let block = match boxes[container].origin {
            BoxOrigin::Anonymous {
                kind: AnonymousBoxKind::Block,
                ..
            } => {
                let Some(parent) = boxes[container].parent() else {
                    return;
                };
                parent
            },
            _ => container,
        };
        let BoxOrigin::Element(origin) = boxes[block].origin else {
            return;
        };
        if !styles.has_first_letter(origin)
            || boxes[block].replaced
            || !matches!(
                boxes[block].display.inside,
                Some(DisplayInside::Flow | DisplayInside::FlowRoot)
            )
            || boxes[block].display == buckram::DisplayRole::INLINE_FLOW
            || (block != container && first_in_flow_child(boxes, block) != Some(container))
            || !first_in_flow_child(boxes, container).is_some_and(|first| roots.contains(&first))
        {
            return;
        }

        let start = self
            .spans
            .iter()
            .find(|span| {
                !span.source.is_some_and(|source| {
                    matches!(
                        boxes[source].origin,
                        BoxOrigin::Pseudo {
                            pseudo: PseudoElement::Marker,
                            ..
                        }
                    )
                })
            })
            .map_or(self.text.len(), |span| span.range.start);
        let end = self
            .events
            .iter()
            .find_map(|event| match event {
                GeometryEvent::Atomic { index, .. } => Some(*index),
                _ => None,
            })
            .unwrap_or(self.text.len());
        let Some(range) = self.text.get(start..end).and_then(first_letter_range) else {
            return;
        };
        let range = start + range.start..start + range.end;

        let spans = std::mem::take(&mut self.spans);
        self.spans.reserve(spans.len() + 2);
        for mut span in spans {
            if span.range.end <= range.start || span.range.start >= range.end {
                self.spans.push(span);
                continue;
            }
            let parent = span
                .owners
                .last()
                .and_then(|id| boxes[*id].origin.node())
                .unwrap_or(origin);
            let Some(style) = styles.first_letter_style(origin, parent, &span.style) else {
                self.spans.push(span);
                continue;
            };
            if span.range.start < range.start {
                let mut leading = span.clone();
                leading.range.end = range.start;
                self.spans.push(leading);
            }
            let mut letter = span.clone();
            letter.range = span.range.start.max(range.start)..span.range.end.min(range.end);
            letter.style = style;
            letter.first_letter = true;
            self.spans.push(letter);
            if span.range.end > range.end {
                span.range.start = range.end;
                self.spans.push(span);
            }
        }
    }
}

fn first_in_flow_child<Id>(boxes: &CssBoxTree<Id>, parent: BoxId) -> Option<BoxId> {
    boxes[parent].children().iter().copied().find(|&child| {
        let child = &boxes[child];
        child.positioning.is_in_flow()
            && child.float == FloatSide::None
            && !matches!(
                child.origin,
                BoxOrigin::Pseudo {
                    pseudo: PseudoElement::Marker,
                    ..
                }
            )
    })
}

/// The CSS 2.2 punctuation classes used by the CSS2 reference suite.
fn first_letter_range(text: &str) -> Option<Range<usize>> {
    let category = CodePointMapData::<GeneralCategory>::new();
    let punctuation = |c| {
        matches!(
            category.get(c),
            GeneralCategory::OpenPunctuation
                | GeneralCategory::ClosePunctuation
                | GeneralCategory::InitialPunctuation
                | GeneralCategory::FinalPunctuation
                | GeneralCategory::OtherPunctuation
        )
    };
    let segmenter = GraphemeClusterSegmenter::new();
    let mut boundaries = segmenter.segment_str(text);
    let mut end = boundaries.next()?;
    let mut graphemes = boundaries
        .map(|next| {
            let cluster = &text[end..next];
            let start = end;
            end = next;
            (
                start,
                next,
                cluster.chars().next().expect("nonempty grapheme"),
            )
        })
        .peekable();
    while graphemes
        .peek()
        .is_some_and(|&(_, _, c)| matches!(c, ' ' | '\t'))
    {
        graphemes.next();
    }
    let &(start, _, _) = graphemes.peek()?;
    while graphemes.peek().is_some_and(|&(_, _, c)| punctuation(c)) {
        graphemes.next();
    }
    let (_, mut end, letter) = graphemes.next()?;
    let letter = category.get(letter);
    if GeneralCategoryGroup::Letter.contains(letter)
        || GeneralCategoryGroup::Number.contains(letter)
        || GeneralCategoryGroup::Symbol.contains(letter)
    {
        while let Some((_, next, _)) = graphemes.next_if(|&(_, _, c)| punctuation(c)) {
            end = next;
        }
        Some(start..end)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css2_first_letter_keeps_punctuation_and_combining_marks() {
        for (text, expected) in [
            ("Test", Some("T")),
            (" )T)est", Some(")T)")),
            ("「e\u{301}」lan", Some("「e\u{301}」")),
            ("67 million", Some("6")),
            ("\nTest", None),
            ("!!!", None),
        ] {
            assert_eq!(first_letter_range(text).map(|range| &text[range]), expected);
        }
    }
}
