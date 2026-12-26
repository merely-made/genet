use super::{CssomRule, CssomRuleKind, StylesheetDiagnostic};
use crate::cascade::{DeclarationBlock, parse_declaration_block};
use crate::css_source::{AuthoredDeclaration, BlockItem, BlockScope, block_items, split_top_level};
use crate::values::read::{named, whole};
use crate::values::{AnimationName, Numeric, NumericKind};

const OFFSETS: std::ops::RangeInclusive<f32> = 0.0..=1.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframes {
    name: Box<str>,
    frames: Vec<Keyframe>,
}

impl Keyframes {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn frames(&self) -> &[Keyframe] {
        &self.frames
    }

    pub(super) fn cssom_rule(&self) -> CssomRule {
        let children = self
            .frames
            .iter()
            .map(Keyframe::cssom_rule)
            .collect::<Vec<_>>();
        let frames = children
            .iter()
            .map(|child| child.css_text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let name = AnimationName::Name(self.name.clone());
        let css_text = format!("@keyframes {name} {{ {frames} }}");
        CssomRule {
            name: Some(self.name.to_string()),
            ..CssomRule::new(CssomRuleKind::Keyframes, css_text, children)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe {
    offset: f64,
    declarations: DeclarationBlock,
    key_text: String,
    declaration_text: String,
}

impl Keyframe {
    pub fn offset(&self) -> f64 {
        self.offset
    }

    pub fn declarations(&self) -> &DeclarationBlock {
        &self.declarations
    }

    pub(super) fn cssom_rule(&self) -> CssomRule {
        let css_text = format!("{} {{ {} }}", self.key_text, self.declaration_text);
        CssomRule {
            style_text: Some(self.declaration_text.clone()),
            key_text: Some(self.key_text.clone()),
            ..CssomRule::new(CssomRuleKind::Keyframe, css_text, Vec::new())
        }
    }
}
pub(super) fn keyframes_name(prelude: &str) -> Option<Box<str>> {
    whole(prelude, AnimationName::read_name)
}

fn keyframe_offsets(prelude: &str) -> Option<Vec<f64>> {
    split_top_level(prelude, ',')
        .into_iter()
        .map(|selector| {
            whole(selector, |parser| {
                named(parser, &[("from", 0.0), ("to", 1.0)]).or_else(|| {
                    let read = Numeric::read(parser, NumericKind::Percentage, &OFFSETS)?;
                    Some(f64::from(read.computed(&OFFSETS).value()))
                })
            })
        })
        .collect()
}

fn keyframe_declarations(body: &str) -> (DeclarationBlock, String) {
    let read = parse_declaration_block(body);
    let belongs = |declaration: &AuthoredDeclaration| {
        let parsed = &declaration.parsed;
        let name = parsed.name.trim_start_matches("-webkit-");
        !parsed.important && (!name.starts_with("animation") || name == "animation-timing-function")
    };
    if read.authored.iter().all(belongs) {
        return (read, body.trim().to_owned());
    }
    let text = read
        .authored
        .iter()
        .filter(|declaration| belongs(declaration))
        .map(|declaration| format!("{}: {};", declaration.parsed.name, declaration.parsed.value))
        .collect::<Vec<_>>()
        .join(" ");
    (parse_declaration_block(&text), text)
}

pub(super) fn parse_keyframes(
    name: &str,
    input: &str,
    diagnostics: &mut Vec<StylesheetDiagnostic>,
) -> Option<Keyframes> {
    let mut frames = Vec::new();
    for item in block_items(input, BlockScope::Nested) {
        let BlockItem::Rule { prelude, body } = item else {
            diagnostics.push(StylesheetDiagnostic::new(
                item.source(),
                "expected a keyframe block",
            ));
            continue;
        };
        let Some(offsets) = keyframe_offsets(prelude) else {
            diagnostics.push(StylesheetDiagnostic::new(
                prelude,
                "invalid keyframe selector",
            ));
            continue;
        };
        let (declarations, declaration_text) = keyframe_declarations(body);
        frames.extend(offsets.into_iter().map(|offset| Keyframe {
            offset,
            declarations: declarations.clone(),
            key_text: prelude.to_owned(),
            declaration_text: declaration_text.clone(),
        }));
    }
    if frames.is_empty() {
        return None;
    }
    frames.sort_by(|left, right| left.offset.total_cmp(&right.offset));
    Some(Keyframes {
        name: name.into(),
        frames,
    })
}
