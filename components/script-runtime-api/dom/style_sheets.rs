use std::borrow::Cow;

use livery::stylesheet::{
    ContainerCondition, CssomRule, CssomRuleKind, RuleEdit, RuleMutationError, Stylesheet,
};

use super::*;

/// The number of a style sheet. It stays the same for as long as the sheet lives, and no other
/// sheet of the document gets it later.
pub type StyleSheetKey = u64;

/// What a host knows about a style sheet besides its rules.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StyleSheetFacts {
    /// The element or the processing instruction that brought the sheet in.
    pub owner: Option<u64>,
    /// The address that a linked or an imported sheet was asked from.
    pub address: Option<String>,
    pub media: String,
    pub is_disabled: bool,
    /// Whether the sheet belongs to the page, and not only to a script that still holds it.
    pub is_attached: bool,
}

/// How it went with the style sheet of an element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StyleSheetOutcome {
    /// Whether the sheet is there, and all that it imports.
    pub is_loaded: bool,
    /// Whether anything had to be loaded for it.
    pub was_asked_for: bool,
}

/// The style sheets of a document as its host keeps them.
pub trait StyleSheetHandler {
    /// The sheets of a document or of a shadow tree in their order, without the imported ones.
    fn sheets_in(&self, root: u64) -> Vec<StyleSheetKey>;
    fn sheet_of(&self, owner: u64) -> Option<StyleSheetKey>;
    fn facts(&self, sheet: StyleSheetKey) -> Option<StyleSheetFacts>;
    /// Loads what the sheet of an element needs, if it isn't there yet, and says how that went.
    /// Nothing for an element that asks for no sheet.
    fn outcome(&self, owner: u64) -> Option<StyleSheetOutcome>;
    fn set_media(&self, sheet: StyleSheetKey, media: &str);
    fn set_disabled(&self, sheet: StyleSheetKey, disabled: bool);
    /// Shows the rules of a sheet, if there is such a sheet.
    fn read(&self, sheet: StyleSheetKey, read: &mut dyn FnMut(&Stylesheet));
    /// The sheet that the import at a place of another sheet brought in.
    fn imported_by(&self, sheet: StyleSheetKey, rule: usize) -> Option<StyleSheetKey>;
    fn insert_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<(), RuleMutationError>;
    fn delete_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError>;
    /// Deletes a rule that a script holds and gives the sheet that keeps it from then on. The rule
    /// is held there: [`Self::release`] ends it.
    fn take_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        index: usize,
    ) -> Result<StyleSheetKey, RuleMutationError>;
    /// Changes a rule. A text that can't stand there changes nothing and gives `false`.
    fn edit_rule(&self, sheet: StyleSheetKey, path: &[usize], edit: RuleEdit<'_>) -> bool;
    /// Keeps a sheet for a script, also when the page drops it.
    fn hold(&self, sheet: StyleSheetKey);
    fn release(&self, sheet: StyleSheetKey);
}

pub(super) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<SheetList>("__sheetList", 1)?;
    engine.set_function::<SheetOf>("__sheetOf", 1)?;
    engine.set_function::<SheetOwner>("__sheetOwner", 2)?;
    engine.set_function::<SheetFact>("__sheetFact", 3)?;
    engine.set_function::<SheetEdit>("__sheetEdit", 4)?;
    engine.set_function::<SheetHold>("__sheetHold", 2)?;
    engine.set_function::<SheetRelease>("__sheetRelease", 2)?;
    engine.set_function::<RuleFact>("__ruleFact", 5)?;
    engine.set_function::<RuleChange>("__ruleEdit", 5)?;
    engine.set_function::<RuleInsert>("__ruleInsert", 5)?;
    engine.set_function::<RuleDelete>("__ruleDelete", 5)
}

pub(super) const BOOTSTRAP: &str = concat!(
    include_str!("style_sheets/objects.js"),
    include_str!("style_sheets/rules.js"),
);

/// The style sheets of the document that the node in argument 0 belongs to.
struct Sheets {
    node: adoption::OwnedNode,
    handler: Rc<dyn StyleSheetHandler>,
}

impl Sheets {
    fn asked<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Option<Self>, E::Error> {
        let node = cx.arg(0);
        let Some(node) = cx.owned_node(&node)? else {
            return Ok(None);
        };
        let handler = node.host().borrow().stylesheets.clone();
        Ok(handler.map(|handler| Self { node, handler }))
    }

    /// The same with the key of a sheet from argument 1.
    fn one<E: ScriptEngine>(
        cx: &mut E::CallCx<'_>,
    ) -> Result<Option<(Self, StyleSheetKey)>, E::Error> {
        let key = text::<E>(cx, 1)?.parse().ok();
        Ok(Self::asked::<E>(cx)?.zip(key))
    }

    /// The title of the element that owns a sheet. A sheet of a shadow tree has none.
    fn title(&self, owner: u64) -> Option<String> {
        let owner = NodeId::from_raw(owner);
        self.node.with_dom(|dom| {
            let title = dom
                .attribute_key(owner, &Namespace::from(""), &LocalName::from("title"))
                .filter(|title| !title.is_empty() && dom.containing_shadow_root(owner).is_none());
            title.map(str::to_owned)
        })
    }
}

fn text<E: ScriptEngine>(cx: &mut E::CallCx<'_>, argument: usize) -> Result<String, E::Error> {
    let value = cx.arg(argument);
    cx.value_to_string(&value)
}

fn text_or_null<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    text: Option<impl AsRef<str>>,
) -> Result<E::Value, E::Error> {
    match text {
        Some(text) => cx.make_string(text.as_ref()),
        None => Ok(cx.make_null()),
    }
}

/// The way to a rule: the places in the lists around it, divided by `/`.
fn path<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    argument: usize,
) -> Result<Option<Vec<usize>>, E::Error> {
    let steps = text::<E>(cx, argument)?;
    if steps.is_empty() {
        return Ok(Some(Vec::new()));
    }
    Ok(steps.split('/').map(|step| step.parse().ok()).collect())
}

struct SheetList;

impl<E: ScriptEngine> NativeFn<E> for SheetList {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let keys = Sheets::asked::<E>(cx)?
            .map(|sheets| sheets.handler.sheets_in(sheets.node.raw()))
            .unwrap_or_default();
        let keys = keys.iter().map(ToString::to_string).collect::<Vec<_>>();
        cx.make_string(&keys.join(" "))
    }
}

struct SheetOf;

impl<E: ScriptEngine> NativeFn<E> for SheetOf {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let key = Sheets::asked::<E>(cx)?
            .and_then(|sheets| sheets.handler.sheet_of(sheets.node.raw()))
            .map(|key| key.to_string());
        text_or_null::<E>(cx, key)
    }
}

struct SheetOwner;

impl<E: ScriptEngine> NativeFn<E> for SheetOwner {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let owner =
            Sheets::one::<E>(cx)?.and_then(|(sheets, key)| sheets.handler.facts(key)?.owner);
        match owner {
            Some(owner) => reflect_pinned::<E>(cx, owner),
            None => Ok(cx.make_null()),
        }
    }
}

struct SheetFact;

impl<E: ScriptEngine> NativeFn<E> for SheetFact {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let fact = text::<E>(cx, 2)?;
        let answer = Sheets::one::<E>(cx)?.and_then(|(sheets, key)| {
            let facts = sheets.handler.facts(key)?;
            match fact.as_str() {
                "href" => facts.address,
                "media" => Some(facts.media),
                "title" => sheets.title(facts.owner?),
                "disabled" => facts.is_disabled.then(String::new),
                "attached" => facts.is_attached.then(String::new),
                _ => None,
            }
        });
        text_or_null::<E>(cx, answer)
    }
}

struct SheetEdit;

impl<E: ScriptEngine> NativeFn<E> for SheetEdit {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (fact, value) = (text::<E>(cx, 2)?, text::<E>(cx, 3)?);
        if let Some((sheets, key)) = Sheets::one::<E>(cx)? {
            match fact.as_str() {
                "media" => sheets.handler.set_media(key, &value),
                "disabled" => sheets.handler.set_disabled(key, !value.is_empty()),
                _ => {},
            }
        }
        Ok(cx.undefined())
    }
}

struct SheetHold;

impl<E: ScriptEngine> NativeFn<E> for SheetHold {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some((sheets, key)) = Sheets::one::<E>(cx)? {
            sheets.handler.hold(key);
        }
        Ok(cx.undefined())
    }
}

struct SheetRelease;

impl<E: ScriptEngine> NativeFn<E> for SheetRelease {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some((sheets, key)) = Sheets::one::<E>(cx)? {
            sheets.handler.release(key);
        }
        Ok(cx.undefined())
    }
}

struct RuleFact;

impl<E: ScriptEngine> NativeFn<E> for RuleFact {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (path, fact, argument) = (path::<E>(cx, 2)?, text::<E>(cx, 3)?, text::<E>(cx, 4)?);
        let rules = style_block::Rules::of_call::<E>(cx);
        let answer = Sheets::one::<E>(cx)?
            .zip(path)
            .and_then(|((sheets, key), path)| {
                if fact == "sheet" {
                    let [import] = path[..] else {
                        return None;
                    };
                    return Some(sheets.handler.imported_by(key, import)?.to_string());
                }
                let mut answer = None;
                sheets.handler.read(key, &mut |sheet| {
                    answer = match path.split_first() {
                        Some((first, rest)) => sheet
                            .items()
                            .get(*first)
                            .and_then(|rule| rule.cssom_rule().at(rest))
                            .and_then(|rule| match fact.as_str() {
                                "text" => Some(rules.rule_text(rule)),
                                fact => fact_of(rule, fact, &argument),
                            }),
                        None => Some(sheet.items().len().to_string()),
                    };
                });
                answer
            });
        text_or_null::<E>(cx, answer)
    }
}

fn fact_of(rule: CssomRule<'_>, fact: &str, argument: &str) -> Option<String> {
    match fact {
        "kind" => Some(kind_name(rule.kind()).to_owned()),
        "count" => Some(rule.child_count().to_string()),
        "selector" => rule.selector_text().map(str::to_owned),
        "declarations" => rule.style_text().map(Cow::into_owned),
        "condition" => rule.condition_text(),
        "conditions" => Some(conditions(rule.container_conditions())),
        "name" => rule.name(),
        "names" => Some(serde_json::json!(rule.layer_names()).to_string()),
        "href" => rule.url().map(str::to_owned),
        "layer" => rule.import_layer(),
        "supports" => rule.supports_text().map(str::to_owned),
        "key" => rule.key_text(),
        "frame" => rule.find_keyframe(argument).map(|index| index.to_string()),
        "descriptor" => rule.counter_descriptor(argument).map(str::to_owned),
        _ => None,
    }
}

fn conditions(conditions: &[ContainerCondition]) -> String {
    let conditions = conditions.iter().map(|condition| {
        serde_json::json!({
            "name": condition.name_text(),
            "query": condition.query_text(),
        })
    });
    serde_json::Value::from_iter(conditions).to_string()
}

fn kind_name(kind: CssomRuleKind) -> &'static str {
    match kind {
        CssomRuleKind::Style => "style",
        CssomRuleKind::NestedDeclarations => "nested-declarations",
        CssomRuleKind::Import => "import",
        CssomRuleKind::FontFace => "font-face",
        CssomRuleKind::Media => "media",
        CssomRuleKind::Container => "container",
        CssomRuleKind::Supports => "supports",
        CssomRuleKind::LayerBlock => "layer-block",
        CssomRuleKind::LayerStatement => "layer-statement",
        CssomRuleKind::Keyframes => "keyframes",
        CssomRuleKind::Keyframe => "keyframe",
        CssomRuleKind::CounterStyle => "counter-style",
        CssomRuleKind::Namespace => "namespace",
    }
}

struct RuleChange;

impl<E: ScriptEngine> NativeFn<E> for RuleChange {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (path, part, text) = (path::<E>(cx, 2)?, text::<E>(cx, 3)?, text::<E>(cx, 4)?);
        let edit = match part.as_str() {
            "selector" => RuleEdit::Selector(&text),
            "declarations" => RuleEdit::Declarations(&text),
            "media" => RuleEdit::Media(&text),
            "name" => RuleEdit::Name(&text),
            "key" => RuleEdit::Key(&text),
            "frame" => RuleEdit::AppendKeyframe(&text),
            name => RuleEdit::CounterDescriptor { name, value: &text },
        };
        let changed = Sheets::one::<E>(cx)?
            .zip(path)
            .is_some_and(|((sheets, key), path)| sheets.handler.edit_rule(key, &path, edit));
        text_or_null::<E>(cx, changed.then_some("changed"))
    }
}

/// The name of the exception for a change that was refused.
fn refusal(error: &RuleMutationError) -> &'static str {
    match error {
        RuleMutationError::IndexSize => "IndexSizeError",
        RuleMutationError::Syntax(_) => "SyntaxError",
        RuleMutationError::Hierarchy => "HierarchyRequestError",
        RuleMutationError::InvalidState => "InvalidStateError",
    }
}

struct RuleInsert;

impl<E: ScriptEngine> NativeFn<E> for RuleInsert {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (group, rule, index) = (path::<E>(cx, 2)?, text::<E>(cx, 3)?, text::<E>(cx, 4)?);
        let result = match (Sheets::one::<E>(cx)?, group, index.parse()) {
            (Some((sheets, key)), Some(group), Ok(index)) => {
                sheets.handler.insert_rule(key, &group, &rule, index)
            },
            _ => Err(RuleMutationError::IndexSize),
        };
        text_or_null::<E>(cx, result.err().as_ref().map(refusal))
    }
}

struct RuleDelete;

impl<E: ScriptEngine> NativeFn<E> for RuleDelete {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (group, index, keep) = (path::<E>(cx, 2)?, text::<E>(cx, 3)?, text::<E>(cx, 4)?);
        let result = match (Sheets::one::<E>(cx)?, group, index.parse()) {
            (Some((sheets, key)), Some(group), Ok(index)) if keep.is_empty() => sheets
                .handler
                .delete_rule(key, &group, index)
                .map(|()| None),
            (Some((sheets, key)), Some(group), Ok(index)) => {
                sheets.handler.take_rule(key, &group, index).map(Some)
            },
            _ => Err(RuleMutationError::IndexSize),
        };
        let answer = match result {
            Ok(kept) => kept.map(|key| key.to_string()),
            Err(error) => Some(refusal(&error).to_owned()),
        };
        text_or_null::<E>(cx, answer)
    }
}
