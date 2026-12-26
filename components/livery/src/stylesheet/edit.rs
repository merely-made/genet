use super::namespace::{declared, only_imports_and_namespaces};
use super::parse::{Context, Head, RuleParser, rebind};
use super::{CssRule, FontFaceRule, Keyframe, RuleMutationError, StyleBlock, Stylesheet};
use crate::css_comments::without_comments;
use crate::css_source::own_declarations;
use crate::media::MediaQueryList;
use crate::selector::{Namespaces, SelectorList};

/// What a script can write into a rule that stands in a sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleEdit<'a> {
    Selector(&'a str),
    /// The declarations of a rule or a keyframe, or the descriptors of `@font-face`.
    Declarations(&'a str),
    /// The queries of `@media` or of an import.
    Media(&'a str),
    /// The name of keyframes or of a counter style.
    Name(&'a str),
    /// The offsets of a keyframe.
    Key(&'a str),
    /// A keyframe that goes behind the others.
    AppendKeyframe(&'a str),
    /// A descriptor of `@counter-style`.
    CounterDescriptor {
        name: &'a str,
        value: &'a str,
    },
}

/// The selectors and the namespaces that a rule is read with.
struct Around {
    parent: Option<SelectorList>,
    namespaces: Namespaces,
}

impl Stylesheet {
    pub fn insert_rule(&mut self, rule: &str, index: usize) -> Result<usize, RuleMutationError> {
        self.insert_rule_in(&[], rule, index)
    }

    pub fn delete_rule(&mut self, index: usize) -> Result<(), RuleMutationError> {
        self.delete_rule_in(&[], index)
    }

    pub fn insert_rule_in(
        &mut self,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<usize, RuleMutationError> {
        let origin = self.origin;
        let number = self.imports_so_far;
        let namespaces = declared(&self.items);
        let head = if only_imports_and_namespaces(&self.items) {
            Head::Namespaces
        } else {
            Head::Over
        };
        let (rules, parent) = self.group_mut(group).ok_or(RuleMutationError::IndexSize)?;
        if index > rules.len() {
            return Err(RuleMutationError::IndexSize);
        }
        let mut parser = RuleParser {
            namespaces,
            head,
            ..RuleParser::new(origin)
        };
        let context = Context {
            parent: parent.as_ref(),
            depth: group.len(),
        };
        let mut rule = parser.single_rule(&without_comments(rule), context)?;
        let mut imports_so_far = number;
        if let CssRule::Import(import) = &mut rule {
            import.number = number;
            imports_so_far += 1;
        }
        rules.insert(index, rule);
        if group.is_empty() && !Head::admits(rules) {
            rules.remove(index);
            return Err(RuleMutationError::Hierarchy);
        }
        self.imports_so_far = imports_so_far;
        self.reindex();
        Ok(index)
    }

    /// Takes a rule out of the sheet or of a group, or a frame out of keyframes.
    pub fn delete_rule_in(
        &mut self,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError> {
        self.take_out(group, index)?;
        self.reindex();
        Ok(())
    }

    /// Takes a rule out as [`Self::delete_rule_in`] does and gives it back in a sheet of its own.
    /// It stands there alone, inside copies of the rules that were around it: the way to it is as
    /// long as before, and every step is 0.
    pub fn take_rule_in(
        &mut self,
        group: &[usize],
        index: usize,
    ) -> Result<Self, RuleMutationError> {
        let (rule, depth) = self.take_out(group, index)?;
        let mut around = Vec::with_capacity(depth);
        let mut rules = self.items.as_slice();
        for step in &group[..depth] {
            around.push(&rules[*step]);
            rules = rules[*step].children();
        }
        let around = around.into_iter();
        let rule = around.rfold(rule, |rule, group| group.with_only(rule));
        let mut alone = Self {
            items: vec![rule],
            origin: self.origin,
            ..Self::default()
        };
        alone.reindex();
        self.reindex();
        Ok(alone)
    }

    /// The rule that was taken out, a frame inside keyframes of its own, and how many groups were
    /// around it.
    fn take_out(
        &mut self,
        group: &[usize],
        index: usize,
    ) -> Result<(CssRule, usize), RuleMutationError> {
        if let Some((CssRule::Keyframes(rule), _)) = self.rule_mut(group) {
            let frame = rule.take(index).ok_or(RuleMutationError::IndexSize)?;
            return Ok((CssRule::Keyframes(frame), group.len() - 1));
        }
        let (rules, _) = self.group_mut(group).ok_or(RuleMutationError::IndexSize)?;
        if index >= rules.len() {
            return Err(RuleMutationError::IndexSize);
        }
        if matches!(rules[index], CssRule::Namespace(_)) && !only_imports_and_namespaces(rules) {
            return Err(RuleMutationError::InvalidState);
        }
        Ok((rules.remove(index), group.len()))
    }

    /// Changes one rule. A text that can't stand there changes nothing.
    pub fn edit_rule(&mut self, path: &[usize], edit: RuleEdit<'_>) -> bool {
        let changed = match self.keyframe_mut(path) {
            Some(frame) => edit_keyframe(frame, edit),
            None => {
                let namespaces = declared(&self.items);
                self.rule_mut(path).is_some_and(|(rule, parent)| {
                    edit_rule(rule, &Around { parent, namespaces }, edit)
                })
            },
        };
        if changed {
            self.reindex();
        }
        changed
    }

    fn rule_mut(&mut self, path: &[usize]) -> Option<(&mut CssRule, Option<SelectorList>)> {
        let (index, group) = path.split_last()?;
        let (rules, parent) = self.group_mut(group)?;
        Some((rules.get_mut(*index)?, parent))
    }

    fn keyframe_mut(&mut self, path: &[usize]) -> Option<&mut Keyframe> {
        let (index, rule) = path.split_last()?;
        match self.rule_mut(rule)? {
            (CssRule::Keyframes(rule), _) => rule.frame_mut(*index),
            _ => None,
        }
    }

    fn group_mut(&mut self, path: &[usize]) -> Option<(&mut Vec<CssRule>, Option<SelectorList>)> {
        let mut rules = &mut self.items;
        let mut parent = None;
        for index in path {
            let rule = rules.get_mut(*index)?;
            if let CssRule::Style(block) = &*rule {
                parent = Some(block.rule.selectors().clone());
            }
            rules = rule.children_mut()?;
        }
        Some((rules, parent))
    }
}

fn edit_keyframe(frame: &mut Keyframe, edit: RuleEdit<'_>) -> bool {
    match edit {
        RuleEdit::Declarations(text) => {
            frame.set_declarations(text);
            true
        },
        RuleEdit::Key(text) => frame.set_key_text(text),
        _ => false,
    }
}

fn edit_rule(rule: &mut CssRule, around: &Around, edit: RuleEdit<'_>) -> bool {
    match (rule, edit) {
        (CssRule::Style(block), RuleEdit::Selector(text)) => {
            set_selectors(block, around, &without_comments(text))
        },
        (
            CssRule::Style(StyleBlock { rule, .. }) | CssRule::NestedDeclarations(rule),
            RuleEdit::Declarations(text),
        ) => {
            rule.set_declarations(&own_declarations(&without_comments(text)));
            true
        },
        (CssRule::FontFace(rule), RuleEdit::Declarations(text)) => {
            *rule = FontFaceRule::parse(&without_comments(text));
            true
        },
        (CssRule::Media(rule), RuleEdit::Media(text)) => {
            rule.query = MediaQueryList::parse(&without_comments(text));
            true
        },
        (CssRule::Import(rule), RuleEdit::Media(text)) => {
            rule.media = MediaQueryList::parse(&without_comments(text));
            true
        },
        (CssRule::Keyframes(rule), RuleEdit::Name(name)) => {
            rule.set_name(name);
            true
        },
        (CssRule::Keyframes(rule), RuleEdit::AppendKeyframe(text)) => rule.append(text),
        (CssRule::CounterStyle(rule), RuleEdit::Name(name)) => rule.set_name(name),
        (CssRule::CounterStyle(rule), RuleEdit::CounterDescriptor { name, value }) => {
            rule.set_descriptor(name, value)
        },
        _ => false,
    }
}

fn set_selectors(block: &mut StyleBlock, around: &Around, text: &str) -> bool {
    let Around { parent, namespaces } = around;
    let parsed = SelectorList::parse_in(text.trim(), parent.as_ref(), namespaces);
    let Ok((selectors, text)) = parsed else {
        return false;
    };
    block.rule.set_selectors(selectors, text);
    rebind(&mut block.children, block.rule.selectors(), namespaces);
    true
}
