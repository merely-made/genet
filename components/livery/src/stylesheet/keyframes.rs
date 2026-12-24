use super::{CssomRule, CssomRuleKind, StylesheetDiagnostic};
use crate::cascade::{DeclarationBlock, parse_declaration_block};
use crate::css_source::{BlockItem, BlockScope, block_items};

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
        CssomRule {
            kind: CssomRuleKind::Keyframes,
            css_text: format!(
                "@keyframes {} {{ {} }}",
                self.name,
                children
                    .iter()
                    .map(|child| child.css_text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            selector_text: None,
            style_text: None,
            condition_text: None,
            name: Some(self.name.to_string()),
            key_text: None,
            children,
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
        CssomRule {
            kind: CssomRuleKind::Keyframe,
            css_text: format!("{} {{ {} }}", self.key_text, self.declaration_text),
            selector_text: None,
            style_text: Some(self.declaration_text.clone()),
            condition_text: None,
            name: None,
            key_text: Some(self.key_text.clone()),
            children: Vec::new(),
        }
    }
}
pub(super) fn keyframes_name(prelude: &str) -> Option<&str> {
    let mut parts = prelude.split_whitespace();
    let at_rule = parts.next()?;
    if !(at_rule.eq_ignore_ascii_case("@keyframes")
        || at_rule.eq_ignore_ascii_case("@-webkit-keyframes"))
    {
        return None;
    }
    let name = parts.next()?.trim();
    (parts.next().is_none() && !name.is_empty()).then_some(name)
}

fn keyframe_offset(prelude: &str) -> Option<f64> {
    match prelude.trim().to_ascii_lowercase().as_str() {
        "from" => Some(0.0),
        "to" => Some(1.0),
        value => value
            .strip_suffix('%')
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
            .map(|value| value / 100.0),
    }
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
        let offsets = prelude
            .split(',')
            .filter_map(keyframe_offset)
            .collect::<Vec<_>>();
        if offsets.is_empty() {
            diagnostics.push(StylesheetDiagnostic::new(
                prelude,
                "invalid keyframe selector",
            ));
            continue;
        }
        let declarations = parse_declaration_block(body);
        frames.extend(offsets.into_iter().map(|offset| Keyframe {
            offset,
            declarations: declarations.clone(),
            key_text: prelude.to_owned(),
            declaration_text: body.trim().to_owned(),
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
