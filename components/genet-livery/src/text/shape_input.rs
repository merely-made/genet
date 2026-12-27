use parley::{InlineBox, InlineBoxKind, RangedBuilder};

use super::opportunities::marks_after_spaces;
use super::shape_style::{ShapeStyle, line_central_baseline};
use super::*;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ShapeInput {
    pub(super) text: Arc<str>,
    styles: Vec<(Range<usize>, ShapeStyle)>,
    cuts: Vec<usize>,
    base_level: u8,
    pub(super) central_baseline: bool,
}

impl ShapeInput {
    pub(super) fn of<Id>(
        text: &str,
        spans: &[SourceSpan<Id>],
        cuts: impl Iterator<Item = usize>,
        root: &ComputedValues,
    ) -> Self {
        let mut styles: Vec<(Range<usize>, ShapeStyle)> = Vec::new();
        for span in spans.iter().filter(|span| !span.range.is_empty()) {
            let style = ShapeStyle::of(&span.style);
            match styles.last_mut() {
                Some((range, last)) if range.end == span.range.start && *last == style => {
                    range.end = span.range.end;
                },
                _ => styles.push((span.range.clone(), style)),
            }
        }
        if styles.is_empty() {
            styles.push((0..text.len(), ShapeStyle::of(root)));
        }
        let wraps_before = |next: &usize| {
            let holds_the_space = spans.partition_point(|span| span.range.end < *next);
            spans[holds_the_space].style.text_wrap_mode == TextWrapMode::Wrap
        };
        let mut cuts = cuts
            .chain(marks_after_spaces(text).filter(wraps_before))
            .filter(|cut| (1..text.len()).contains(cut))
            .collect::<Vec<_>>();
        cuts.sort_unstable();
        cuts.dedup();
        Self {
            text: text.into(),
            styles,
            cuts,
            base_level: u8::from(root.direction == Direction::Rtl),
            central_baseline: line_central_baseline(root),
        }
    }

    pub(super) fn apply(&self, builder: &mut RangedBuilder<'_, ()>) {
        builder.set_base_level(Some(self.base_level));
        builder.push_default(StyleProperty::CentralBaseline(Some(self.central_baseline)));
        let defaults = self.styles[0].1.properties().collect::<Vec<_>>();
        for property in &defaults {
            builder.push_default(property.clone());
        }
        for (range, style) in &self.styles[1..] {
            for (property, default) in style.properties().zip(&defaults) {
                if property != *default {
                    builder.push(property, range.clone());
                }
            }
        }
        for &index in &self.cuts {
            builder.push_inline_box(InlineBox {
                id: 0,
                kind: InlineBoxKind::InFlow,
                index,
                width: 0.0,
                height: 0.0,
            });
        }
    }
}

#[cfg(test)]
mod tests;
