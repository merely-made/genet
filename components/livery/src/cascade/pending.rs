use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use super::{
    Declaration, DeclaredValue, PendingSubstitution, WideKeyword, parse_declaration_block,
};
use crate::custom::{CustomProperties, substitute};
use crate::{PropertyId, ShorthandId};

const MOST_TEXTS: usize = 2048;

#[derive(Default)]
pub(crate) struct ParsedTexts(Mutex<HashMap<String, Vec<Parsed>>>);

enum Parsed {
    Longhand(PropertyId, DeclaredValue),
    Shorthand(ShorthandId, Vec<Declaration>),
    /// A text that is one keyword for all longhands.
    Keyword(ShorthandId, DeclaredValue),
}

pub(super) fn resolve_pending(
    pending: &PendingSubstitution,
    property: PropertyId,
    custom: &CustomProperties,
) -> DeclaredValue {
    let Some(ParsedTexts(texts)) = custom.parsed_texts() else {
        return Parsed::new(pending, property, custom).value(property);
    };
    let mut texts = texts.lock().unwrap_or_else(PoisonError::into_inner);
    let held = texts
        .get(&pending.raw)
        .and_then(|uses| uses.iter().find(|held| held.is_for(pending, property)));
    if let Some(held) = held {
        return held.value(property);
    }
    let parsed = Parsed::new(pending, property, custom);
    let value = parsed.value(property);
    if texts.len() >= MOST_TEXTS {
        texts.clear();
    }
    texts.entry(pending.raw.clone()).or_default().push(parsed);
    value
}

impl Parsed {
    fn new(pending: &PendingSubstitution, property: PropertyId, custom: &CustomProperties) -> Self {
        let text = substitute(&pending.raw, custom).ok();
        let Some(shorthand) = pending.from_shorthand else {
            let value = text.and_then(|text| DeclaredValue::parse(property, &text).ok());
            return Self::Longhand(property, value.unwrap_or(DeclaredValue::Unset));
        };
        if let Some(keyword) = text.as_deref().and_then(WideKeyword::parse) {
            return Self::Keyword(shorthand, keyword.into());
        }
        let name = shorthand.metadata().name;
        let block = text.map(|text| parse_declaration_block(&format!("{name}: {text}")));
        Self::Shorthand(shorthand, block.unwrap_or_default().declarations)
    }

    fn is_for(&self, pending: &PendingSubstitution, property: PropertyId) -> bool {
        match (self, pending.from_shorthand) {
            (Self::Longhand(held, _), None) => *held == property,
            (Self::Shorthand(held, _) | Self::Keyword(held, _), Some(shorthand)) => {
                *held == shorthand
            },
            _ => false,
        }
    }

    fn value(&self, property: PropertyId) -> DeclaredValue {
        let value = match self {
            Self::Longhand(_, value) | Self::Keyword(_, value) => Some(value),
            Self::Shorthand(_, longhands) => longhands
                .iter()
                .find(|declaration| declaration.property == property)
                .map(|declaration| &declaration.value),
        };
        match value {
            None | Some(DeclaredValue::Pending(_)) => DeclaredValue::Unset,
            Some(value) => value.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn held(custom: &CustomProperties) -> usize {
        custom.parsed_texts().unwrap().0.lock().unwrap().len()
    }

    fn values(css: &str, custom: &CustomProperties) -> Vec<DeclaredValue> {
        let declarations = parse_declaration_block(css).declarations;
        let resolve = |declaration: &Declaration| match &declaration.value {
            DeclaredValue::Pending(pending) => {
                resolve_pending(pending, declaration.property, custom)
            },
            value => value.clone(),
        };
        declarations.iter().map(resolve).collect()
    }

    #[test]
    fn one_text_is_parsed_once_for_all_that_use_it() {
        let names = BTreeMap::from([("--gap".to_owned(), "4px".to_owned())]);
        let custom = CustomProperties::from(names);
        let stated = values("padding: 1px 4px; width: 4px; height: 4px", &custom);
        for _ in 0..2 {
            let css = "padding: 1px var(--gap); width: var(--gap); height: var(--gap)";
            assert_eq!(values(css, &custom), stated);
            assert_eq!(held(&custom), 2);
        }
        assert_eq!(
            values("width: var(--none)", &custom),
            [DeclaredValue::Unset]
        );
    }

    #[test]
    fn what_is_kept_stays_bounded() {
        let names = BTreeMap::from([("--gap".to_owned(), "4px".to_owned())]);
        let custom = CustomProperties::from(names);
        for step in 0..MOST_TEXTS + 5 {
            let css = format!("width: calc(var(--gap) + {step}px)");
            assert_ne!(values(&css, &custom), [DeclaredValue::Unset]);
            assert!(held(&custom) <= MOST_TEXTS);
        }
        assert_eq!(held(&custom), 5);
    }
}
