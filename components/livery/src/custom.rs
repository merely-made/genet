use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use crate::cascade::ParsedTexts;

#[derive(Clone, Default)]
pub struct CustomProperties(Option<Arc<Shared>>);

struct Shared {
    values: BTreeMap<String, String>,
    parsed: ParsedTexts,
}

impl CustomProperties {
    pub(crate) fn parsed_texts(&self) -> Option<&ParsedTexts> {
        self.0.as_deref().map(|shared| &shared.parsed)
    }
}

impl From<BTreeMap<String, String>> for CustomProperties {
    fn from(values: BTreeMap<String, String>) -> Self {
        Self((!values.is_empty()).then(|| {
            let parsed = ParsedTexts::default();
            Arc::new(Shared { values, parsed })
        }))
    }
}

impl Deref for CustomProperties {
    type Target = BTreeMap<String, String>;

    fn deref(&self) -> &Self::Target {
        static NONE: BTreeMap<String, String> = BTreeMap::new();
        self.0.as_deref().map_or(&NONE, |shared| &shared.values)
    }
}

impl PartialEq for CustomProperties {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(one), Some(other)) if Arc::ptr_eq(one, other) => true,
            _ => **self == **other,
        }
    }
}

impl fmt::Debug for CustomProperties {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(formatter)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomDeclaration {
    pub name: String,
    pub value: CustomDeclaredValue,
    pub important: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CustomDeclaredValue {
    Value(String),
    Initial,
    Inherit,
    Unset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SubstitutionError;

const SUBSTITUTION_BUDGET: usize = 65_536;
const REFERENCE_DEPTH_LIMIT: usize = 128;

pub fn contains_var(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active {
                quote = None;
            }
            index += 1;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'v' | b'V' => {
                let boundary = index == 0 || !is_ident_byte(bytes[index - 1]);
                if boundary && is_var_open(&bytes[index..]) {
                    return true;
                }
            },
            _ => {},
        }
        index += 1;
    }
    false
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn is_var_open(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[..3].eq_ignore_ascii_case(b"var") && bytes[3] == b'('
}

pub fn substitute(raw: &str, map: &CustomProperties) -> Result<String, SubstitutionError> {
    let mut budget = SUBSTITUTION_BUDGET;
    substitute_with(raw, &mut |name| map.get(name).cloned(), &mut budget)
}

fn substitute_with(
    raw: &str,
    resolve: &mut dyn FnMut(&str) -> Option<String>,
    budget: &mut usize,
) -> Result<String, SubstitutionError> {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut index = 0;
    while index < raw.len() {
        let ch = raw[index..].chars().next().expect("in-bounds char");
        if let Some(active) = quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active {
                quote = None;
            }
            index += ch.len_utf8();
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                out.push(ch);
                index += ch.len_utf8();
            },
            'v' | 'V'
                if (index == 0 || !is_ident_byte(bytes[index - 1]))
                    && is_var_open(&bytes[index..]) =>
            {
                let open = index + 3;
                let close = matching_paren(raw, open).ok_or(SubstitutionError)?;
                let arguments = &raw[open + 1..close];
                let (name, fallback) = split_var_arguments(arguments);
                let name = name.trim();
                if !name.starts_with("--") || name.len() <= 2 {
                    return Err(SubstitutionError);
                }
                let replacement = match resolve(name) {
                    Some(value) => value,
                    None => match fallback {
                        Some(fallback) => substitute_with(fallback, resolve, budget)?,
                        None => return Err(SubstitutionError),
                    },
                };
                *budget = budget
                    .checked_sub(replacement.len())
                    .ok_or(SubstitutionError)?;
                out.push_str(replacement.trim());
                index = close + 1;
            },
            _ => {
                out.push(ch);
                index += ch.len_utf8();
            },
        }
    }
    Ok(out)
}

fn matching_paren(input: &str, open: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    debug_assert_eq!(bytes[open], b'(');
    let mut depth = 0_u32;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (offset, byte) in bytes.iter().copied().enumerate().skip(open) {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active {
                quote = None;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(offset);
                }
            },
            _ => {},
        }
    }
    None
}

fn split_var_arguments(arguments: &str) -> (&str, Option<&str>) {
    let bytes = arguments.as_bytes();
    let mut depth = 0_u32;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active {
                quote = None;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                return (&arguments[..index], Some(&arguments[index + 1..]));
            },
            _ => {},
        }
    }
    (arguments, None)
}

pub(crate) fn resolve_custom_map<'a>(
    parent: Option<&CustomProperties>,
    winners: impl IntoIterator<Item = (&'a str, &'a CustomDeclaredValue)>,
) -> CustomProperties {
    let mut names = Names {
        inherited: parent.cloned().unwrap_or_default(),
        declared: BTreeMap::new(),
        settled: BTreeMap::new(),
        open: Vec::new(),
    };
    for (name, value) in winners {
        match value {
            CustomDeclaredValue::Value(raw) => {
                names.declared.insert(name, raw);
            },
            CustomDeclaredValue::Initial => {
                names.settled.insert(name, None);
            },
            CustomDeclaredValue::Inherit | CustomDeclaredValue::Unset => {},
        }
    }
    while let Some((name, raw)) = names.declared.pop_first() {
        names.settle(name, raw);
    }
    let Names {
        inherited,
        mut settled,
        ..
    } = names;
    settled.retain(|name, value| inherited.get(*name).map(String::as_str) != value.as_deref());
    if settled.is_empty() {
        return inherited;
    }
    let mut values = BTreeMap::clone(&inherited);
    for (name, value) in settled {
        match value {
            Some(value) => values.insert(name.to_owned(), value.into_owned()),
            None => values.remove(name),
        };
    }
    values.into()
}

struct Names<'a> {
    inherited: CustomProperties,
    declared: BTreeMap<&'a str, &'a str>,
    settled: BTreeMap<&'a str, Option<Cow<'a, str>>>,
    open: Vec<&'a str>,
}

impl<'a> Names<'a> {
    fn look_up(&mut self, name: &str) -> Option<String> {
        if let Some(settled) = self.settled.get(name) {
            return settled.as_deref().map(str::to_owned);
        }
        if let Some(start) = self.open.iter().position(|open| *open == name) {
            let cycle = self.open[start..].iter().map(|member| (*member, None));
            self.settled.extend(cycle);
            return None;
        }
        match self.declared.remove_entry(name) {
            Some((name, raw)) => self.settle(name, raw).map(str::to_owned),
            None => self.inherited.get(name).cloned(),
        }
    }

    fn settle(&mut self, name: &'a str, raw: &'a str) -> Option<&str> {
        let value = if self.open.len() >= REFERENCE_DEPTH_LIMIT {
            None
        } else if !contains_var(raw) {
            Some(Cow::Borrowed(raw))
        } else {
            self.open.push(name);
            let mut budget = SUBSTITUTION_BUDGET;
            let mut look_up = |reference: &str| self.look_up(reference);
            let value = substitute_with(raw, &mut look_up, &mut budget);
            self.open.pop();
            value.ok().map(Cow::Owned)
        };
        self.settled.entry(name).or_insert(value).as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared<'a>(
        values: &'a [(&'a str, CustomDeclaredValue)],
    ) -> Vec<(&'a str, &'a CustomDeclaredValue)> {
        values.iter().map(|(name, value)| (*name, value)).collect()
    }

    fn value(text: &str) -> CustomDeclaredValue {
        CustomDeclaredValue::Value(text.to_owned())
    }

    fn is_shared(one: &CustomProperties, other: &CustomProperties) -> bool {
        Arc::ptr_eq(one.0.as_ref().unwrap(), other.0.as_ref().unwrap())
    }

    #[test]
    fn a_child_that_changes_nothing_shares_its_parents_map() {
        let root = [
            ("--gap", value("4px")),
            ("--wide", value("calc(2 * var(--gap))")),
        ];
        let parent = resolve_custom_map(None, declared(&root));
        assert_eq!(parent["--wide"], "calc(2 * 4px)");
        for same in [
            vec![],
            declared(&root),
            declared(&[
                ("--gap", CustomDeclaredValue::Inherit),
                ("--none", CustomDeclaredValue::Initial),
            ]),
        ] {
            assert!(is_shared(&resolve_custom_map(Some(&parent), same), &parent));
        }
        let own = [("--gap", value("5px"))];
        let child = resolve_custom_map(Some(&parent), declared(&own));
        assert_eq!(
            (&*child["--gap"], &*child["--wide"]),
            ("5px", "calc(2 * 4px)")
        );
        assert_eq!(parent["--gap"], "4px");
        assert_ne!(child, parent);
    }

    #[test]
    fn a_circle_of_names_counts_as_unset() {
        let circle = [
            ("--one", value("var(--two, 1px)")),
            ("--two", value("var(--one, 2px)")),
            ("--out", value("var(--one, 3px)")),
        ];
        let resolved = resolve_custom_map(None, declared(&circle));
        assert_eq!(resolved.keys().collect::<Vec<_>>(), ["--out"]);
        assert_eq!(resolved["--out"], "3px");
    }
}
