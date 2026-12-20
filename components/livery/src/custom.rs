use std::collections::{BTreeMap, BTreeSet};

pub type CustomProperties = BTreeMap<String, String>;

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

pub fn resolve_custom_map(
    parent: Option<&CustomProperties>,
    winners: impl IntoIterator<Item = (String, CustomDeclaredValue)>,
) -> CustomProperties {
    let mut resolved: CustomProperties = parent.cloned().unwrap_or_default();
    let mut raws: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in winners {
        match value {
            CustomDeclaredValue::Value(raw) => {
                resolved.remove(&name);
                raws.insert(name, raw);
            },
            CustomDeclaredValue::Initial => {
                resolved.remove(&name);
                raws.remove(&name);
            },
            CustomDeclaredValue::Inherit | CustomDeclaredValue::Unset => {
                raws.remove(&name);
                match parent.and_then(|parent| parent.get(&name)) {
                    Some(value) => {
                        resolved.insert(name, value.clone());
                    },
                    None => {
                        resolved.remove(&name);
                    },
                }
            },
        }
    }

    let names: Vec<String> = raws.keys().cloned().collect();
    let mut state = ResolutionState {
        raws,
        resolved,
        invalid: BTreeSet::new(),
        visiting: Vec::new(),
    };
    for name in names {
        resolve_name(&name, &mut state);
    }
    state.resolved
}

struct ResolutionState {
    raws: BTreeMap<String, String>,
    resolved: CustomProperties,
    invalid: BTreeSet<String>,
    visiting: Vec<String>,
}

fn resolve_name(name: &str, state: &mut ResolutionState) -> Option<String> {
    if let Some(done) = state.resolved.get(name) {
        return Some(done.clone());
    }
    if state.invalid.contains(name) {
        return None;
    }
    if let Some(position) = state.visiting.iter().position(|active| active == name) {
        let (invalid, visiting) = (&mut state.invalid, &state.visiting);
        for member in &visiting[position..] {
            invalid.insert(member.clone());
        }
        return None;
    }
    let raw = state.raws.get(name).cloned()?;
    if state.visiting.len() >= REFERENCE_DEPTH_LIMIT {
        state.invalid.insert(name.to_owned());
        return None;
    }
    state.visiting.push(name.to_owned());
    let mut budget = SUBSTITUTION_BUDGET;
    let outcome = substitute_with(
        &raw,
        &mut |reference| resolve_name(reference, state),
        &mut budget,
    );
    state.visiting.pop();
    if state.invalid.contains(name) {
        return None;
    }
    match outcome {
        Ok(value) => {
            state.resolved.insert(name.to_owned(), value.clone());
            Some(value)
        },
        Err(SubstitutionError) => {
            state.invalid.insert(name.to_owned());
            None
        },
    }
}
