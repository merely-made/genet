use super::{Locator, NameMatch, is_known};
use crate::Toggled;

const SHAPE: &str = "a control is named by its role, its name in quotes, or its state in brackets";

impl Locator {
    /// Reads a locator from the start of a text and hands back what comes after it.
    pub fn parse(text: &str) -> Result<(Self, &str), String> {
        let mut rest = text.trim_start();
        let mut surface = None;
        if let Some(after) = rest.strip_prefix("surface:") {
            let (name, after) = word(after);
            if name.is_empty() || !rest["surface:".len()..].starts_with(name) {
                return Err("surface: wants a name".into());
            }
            (surface, rest) = (Some(name.to_owned()), after);
        }
        let (mut locator, mut rest) = part(rest)?;
        locator.surface = surface;
        let mut inner = &mut locator;
        while let ("in", after) = word(rest) {
            let outer;
            (outer, rest) = part(after)?;
            inner = inner.within.insert(Box::new(outer));
        }
        Ok((locator, rest))
    }
}

/// The next word, and what follows it without the white space in between.
fn word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let end = text.find(|c: char| c.is_whitespace() || matches!(c, '"' | '[' | ']' | '~' | '='));
    let (word, rest) = text.split_at(end.unwrap_or(text.len()));
    (word, rest.trim_start())
}

/// A text in quotes at the start, and what follows it.
fn string(text: &str) -> Result<Option<(String, &str)>, String> {
    let Some(inside) = text.strip_prefix('"') else {
        return Ok(None);
    };
    let (mut out, mut escaped) = (String::new(), false);
    for (at, c) in inside.char_indices() {
        match c {
            _ if std::mem::take(&mut escaped) => out.push(c),
            '\\' => escaped = true,
            '"' => return Ok(Some((out, inside[at + 1..].trim_start()))),
            _ => out.push(c),
        }
    }
    Err("a quote isn't closed".into())
}

fn part(text: &str) -> Result<(Locator, &str), String> {
    let mut locator = Locator::default();
    let (role, mut rest) = word(text);
    if !role.is_empty() {
        if !is_known(role) {
            return Err(format!("{role:?} is no role: {SHAPE}"));
        }
        locator.role = Some(role.to_owned());
    }
    let (partly, after) = match rest.strip_prefix('~') {
        Some(after) => (true, after),
        None => (false, rest),
    };
    match string(after)? {
        Some((name, after)) => {
            rest = after;
            locator.name = Some(match partly {
                true => NameMatch::Contains(name),
                false => NameMatch::Exact(name),
            });
        },
        None if partly => return Err("~ wants a part of the name in quotes after it".into()),
        None => {},
    }
    while let Some(inside) = rest.strip_prefix('[') {
        rest = mark(&mut locator, inside)?;
    }
    if locator == Locator::default() {
        return Err(SHAPE.into());
    }
    Ok((locator, rest))
}

/// What stands between brackets.
fn mark<'t>(locator: &mut Locator, inside: &'t str) -> Result<&'t str, String> {
    let (name, mut rest) = word(inside);
    let mut value = None;
    if let Some(after) = rest.strip_prefix('=') {
        let after = after.trim_start();
        let text;
        (text, rest) = match string(after)? {
            Some(quoted) => quoted,
            None => {
                let end = after.find(']').unwrap_or(after.len());
                (after[..end].trim().to_owned(), &after[end..])
            },
        };
        value = Some(text);
    }
    let Some(rest) = rest.strip_prefix(']') else {
        return Err(format!("[{name} isn't closed"));
    };
    let wrong = || format!("[{name}={}] can't be", value.clone().unwrap_or_default());
    let on = || match value.as_deref() {
        None | Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) => Err(wrong()),
    };
    let toggled = || match value.as_deref() {
        Some("mixed") => Ok(Toggled::Mixed),
        _ => on().map(|on| if on { Toggled::On } else { Toggled::Off }),
    };
    let from_one = || {
        let number = value.as_deref().and_then(|value| value.parse().ok());
        number.filter(|number| *number >= 1).ok_or_else(wrong)
    };
    let text = || {
        value
            .clone()
            .ok_or_else(|| format!("[{name}] wants a value: [{name}=…]"))
    };
    let states = &mut locator.states;
    match name {
        "checked" => states.checked = Some(toggled()?),
        "pressed" => states.pressed = Some(toggled()?),
        "selected" => states.selected = Some(on()?),
        "expanded" => states.expanded = Some(on()?),
        "disabled" => states.disabled = Some(on()?),
        "focused" => states.focused = Some(on()?),
        "level" => states.level = Some(from_one()?),
        "value" => states.value = Some(text()?),
        "key" => locator.key = Some(text()?),
        "nth" => locator.nth = Some(from_one()?),
        _ => return Err(format!("[{name}] is nothing that a control has")),
    }
    Ok(rest.trim_start())
}
