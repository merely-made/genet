use cssparser::Parser;

use super::StylesheetDiagnostic;
use crate::cascade::{DeclarationBlock, parse_declaration_block};
use crate::css_comments::without_comments;
use crate::css_source::{
    AuthoredDeclaration, BlockItem, BlockScope, block_items, own_declarations,
};
use crate::values::read::{named, whole};
use crate::values::{AnimationName, Numeric, NumericKind, format_number};

/// A `@keyframes` rule with its frames in the order in which they were written.
#[derive(Clone, Debug, PartialEq)]
pub struct Keyframes {
    name: Box<str>,
    frames: Vec<Keyframe>,
}

impl Keyframes {
    pub(super) fn parse(
        name: Box<str>,
        body: &str,
        diagnostics: &mut Vec<StylesheetDiagnostic>,
    ) -> Self {
        let mut frames = Vec::new();
        for item in block_items(body, BlockScope::Nested) {
            match Keyframe::read(item) {
                Ok(frame) => frames.push(frame),
                Err(message) => {
                    diagnostics.push(StylesheetDiagnostic::new(item.source(), message));
                },
            }
        }
        Self { name, frames }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn set_name(&mut self, name: &str) {
        self.name = name.into();
    }

    pub fn frames(&self) -> &[Keyframe] {
        &self.frames
    }

    pub(super) fn frame_mut(&mut self, index: usize) -> Option<&mut Keyframe> {
        self.frames.get_mut(index)
    }

    /// The frames in the order of their offsets, which go from 0 to 1. Of two frames with one
    /// offset the later one wins, and it stands later.
    pub fn steps(&self) -> Vec<(f64, &Keyframe)> {
        let frames = self.frames.iter();
        let mut steps = frames
            .flat_map(|frame| frame.offsets().map(move |offset| (offset, frame)))
            .collect::<Vec<_>>();
        steps.sort_by(|one, other| one.0.total_cmp(&other.0));
        steps
    }

    /// The last frame that has exactly these offsets in this order.
    pub fn find(&self, selector: &str) -> Option<usize> {
        let percentages = read_percentages(&without_comments(selector))?;
        self.frames
            .iter()
            .rposition(|frame| frame.percentages == percentages)
    }

    /// Puts a frame behind the others. A text that isn't one frame changes nothing.
    pub(super) fn append(&mut self, text: &str) -> bool {
        let clean = without_comments(text);
        let [item @ BlockItem::Rule { body, .. }] = block_items(&clean, BlockScope::Nested)[..]
        else {
            return false;
        };
        let end = body.as_ptr().addr() + body.len() - clean.as_ptr().addr();
        if !matches!(clean[end..].trim(), "" | "}") {
            return false;
        }
        let frame = Keyframe::read(item).ok();
        let is_frame = frame.is_some();
        self.frames.extend(frame);
        is_frame
    }

    /// Takes a frame out, as keyframes of this name that have no other frame.
    pub(super) fn take(&mut self, index: usize) -> Option<Self> {
        (index < self.frames.len()).then(|| Self {
            name: self.name.clone(),
            frames: vec![self.frames.remove(index)],
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe {
    percentages: Box<[f64]>,
    declarations: DeclarationBlock,
    declaration_text: String,
}

impl Keyframe {
    fn read(item: BlockItem<'_>) -> Result<Self, &'static str> {
        let BlockItem::Rule { prelude, body } = item else {
            return Err("expected a keyframe block");
        };
        let percentages = read_percentages(prelude).ok_or("invalid keyframe selector")?;
        let (declarations, declaration_text) = read_declarations(body);
        Ok(Self {
            percentages,
            declarations,
            declaration_text,
        })
    }

    pub fn offsets(&self) -> impl Iterator<Item = f64> {
        self.percentages.iter().map(|percentage| percentage / 100.0)
    }

    pub fn declarations(&self) -> &DeclarationBlock {
        &self.declarations
    }

    pub fn declaration_text(&self) -> &str {
        &self.declaration_text
    }

    pub(super) fn set_declarations(&mut self, text: &str) {
        (self.declarations, self.declaration_text) = read_declarations(&without_comments(text));
    }

    pub fn key_text(&self) -> String {
        let percentages = self.percentages.iter();
        let percentages = percentages.map(|percentage| format_number(*percentage as f32) + "%");
        percentages.collect::<Vec<_>>().join(", ")
    }

    pub(super) fn set_key_text(&mut self, text: &str) -> bool {
        let percentages = read_percentages(&without_comments(text));
        let is_selector = percentages.is_some();
        if let Some(percentages) = percentages {
            self.percentages = percentages;
        }
        is_selector
    }
}

pub(super) fn keyframes_name(prelude: &str) -> Option<Box<str>> {
    whole(prelude, AnimationName::read_name)
}

fn read_declarations(body: &str) -> (DeclarationBlock, String) {
    let text = own_declarations(body);
    let read = parse_declaration_block(&text);
    if read.authored.iter().all(belongs_in_a_frame) {
        return (read, text);
    }
    let fitting = read.authored.iter().filter(|one| belongs_in_a_frame(one));
    let fitting = fitting.map(|one| format!("{}: {}", one.parsed.name, one.parsed.value));
    let text = fitting.collect::<Vec<_>>().join("; ");
    (parse_declaration_block(&text), text)
}

/// Frames take no `!important` and, of what describes the animation itself, only how it goes on
/// from the frame.
fn belongs_in_a_frame(declaration: &AuthoredDeclaration) -> bool {
    let parsed = &declaration.parsed;
    let name = parsed.name.trim_start_matches("-webkit-");
    !parsed.important
        && (!name.starts_with("animation")
            || matches!(name, "animation-timing-function" | "animation-composition"))
}

fn read_percentages(selector: &str) -> Option<Box<[f64]>> {
    whole(selector, |parser| {
        let mut percentages = vec![read_percentage(parser)?];
        while !parser.is_exhausted() {
            parser.expect_comma().ok()?;
            percentages.push(read_percentage(parser)?);
        }
        Some(percentages.into())
    })
}

fn read_percentage(parser: &mut Parser<'_>) -> Option<f64> {
    const PART: std::ops::RangeInclusive<f32> = 0.0..=1.0;
    if let Some(end) = named(parser, &[("from", 0.0), ("to", 100.0)]) {
        return Some(end);
    }
    parser.skip_whitespace();
    let start = parser.position();
    let percentage = Numeric::read(parser, NumericKind::Percentage, &PART)?;
    if percentage.is_math() {
        return Some(f64::from(percentage.computed(&PART).amount()));
    }
    parser.slice_from(start).strip_suffix('%')?.parse().ok()
}
