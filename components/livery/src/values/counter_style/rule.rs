use std::collections::HashMap;
use std::fmt::Write;
use std::mem::discriminant;
use std::sync::Arc;

use cssparser::{Parser, Token};

use super::algorithms::Algorithm;
use super::generate::Bounds;
use super::{CounterStyle, CounterStyleName, ParserError, System, parse_integer};
use crate::css_source::{BlockItem, BlockScope, block_items, split_top_level};

const MAX_EXTENDS_DEPTH: usize = 128;
const RESERVED: [&str; 7] = [
    "none",
    "decimal",
    "disc",
    "square",
    "circle",
    "disclosure-open",
    "disclosure-closed",
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CounterStyleDescriptor {
    System,
    Symbols,
    AdditiveSymbols,
    Negative,
    Prefix,
    Suffix,
    Pad,
    Range,
    Fallback,
    SpeakAs,
}

impl CounterStyleDescriptor {
    const ALL: [Self; 10] = [
        Self::System,
        Self::Symbols,
        Self::AdditiveSymbols,
        Self::Negative,
        Self::Prefix,
        Self::Suffix,
        Self::Pad,
        Self::Range,
        Self::Fallback,
        Self::SpeakAs,
    ];

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|descriptor| name.eq_ignore_ascii_case(descriptor.name()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Symbols => "symbols",
            Self::AdditiveSymbols => "additive-symbols",
            Self::Negative => "negative",
            Self::Prefix => "prefix",
            Self::Suffix => "suffix",
            Self::Pad => "pad",
            Self::Range => "range",
            Self::Fallback => "fallback",
            Self::SpeakAs => "speak-as",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum AuthoredSystem {
    Own(System),
    Extends(CounterStyleName),
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    System(AuthoredSystem),
    Symbols(Arc<[String]>),
    AdditiveSymbols(Arc<[(i32, String)]>),
    Negative(String, String),
    Prefix(String),
    Suffix(String),
    Range(Bounds),
    Pad(usize, String),
    SpeakAs,
    Fallback(CounterStyleName),
}

#[derive(Clone, Debug, PartialEq)]
struct Descriptor {
    id: CounterStyleDescriptor,
    value: Value,
    text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CounterStyleRule {
    name: CounterStyleName,
    descriptors: Vec<Descriptor>,
}

impl CounterStyleRule {
    pub fn parse(name: &str, body: &str) -> Option<Self> {
        Some(Self::with_name(own_name(name)?, body))
    }

    fn with_name(name: CounterStyleName, body: &str) -> Self {
        let mut rule = Self {
            name,
            descriptors: Vec::new(),
        };
        for declaration in split_top_level(body, ';') {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            if let Some(descriptor) = Descriptor::parse(name.trim(), value) {
                rule.put(descriptor);
            }
        }
        rule
    }

    /// Takes a descriptor over in the place of an earlier one.
    fn put(&mut self, descriptor: Descriptor) {
        match self
            .descriptors
            .binary_search_by_key(&descriptor.id, |existing| existing.id)
        {
            Ok(place) => self.descriptors[place] = descriptor,
            Err(place) => self.descriptors.insert(place, descriptor),
        }
    }

    pub fn name(&self) -> &CounterStyleName {
        &self.name
    }

    pub(crate) fn set_name(&mut self, name: &str) -> bool {
        let name = own_name(name);
        let is_name = name.is_some();
        if let Some(name) = name {
            self.name = name;
        }
        is_name
    }

    pub fn descriptor(&self, name: &str) -> Option<&str> {
        let id = CounterStyleDescriptor::named(name)?;
        self.descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .map(|descriptor| descriptor.text.as_str())
    }

    /// Replaces the value of a descriptor. Nothing changes when the value is wrong, when the rule
    /// would count by another system, or when that system would lack its symbols.
    pub(crate) fn set_descriptor(&mut self, name: &str, value: &str) -> bool {
        let Some(descriptor) = Descriptor::parse(name, value) else {
            return false;
        };
        if let Value::System(system) = &descriptor.value
            && !self.system().counts_like(system)
        {
            return false;
        }
        let gives_symbols = matches!(
            descriptor.id,
            CounterStyleDescriptor::Symbols | CounterStyleDescriptor::AdditiveSymbols
        );
        let mut changed = self.clone();
        changed.put(descriptor);
        let is_possible = !gives_symbols || changed.defines_a_style();
        if is_possible {
            *self = changed;
        }
        is_possible
    }

    pub fn descriptor_text(&self) -> String {
        self.descriptors
            .iter()
            .map(|descriptor| format!("{}: {};", descriptor.id.name(), descriptor.text))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn system(&self) -> &AuthoredSystem {
        self.descriptors
            .iter()
            .find_map(|descriptor| match &descriptor.value {
                Value::System(system) => Some(system),
                _ => None,
            })
            .unwrap_or(&AuthoredSystem::Own(System::Symbolic))
    }

    pub(super) fn defines_a_style(&self) -> bool {
        let mut symbols = 0;
        let mut additive = 0;
        for descriptor in &self.descriptors {
            match &descriptor.value {
                Value::Symbols(values) => symbols = values.len(),
                Value::AdditiveSymbols(values) => additive = values.len(),
                _ => {},
            }
        }
        match self.system() {
            AuthoredSystem::Extends(_) => symbols == 0 && additive == 0,
            AuthoredSystem::Own(System::Additive) => additive > 0,
            AuthoredSystem::Own(system) => symbols >= system.minimum_symbols(),
        }
    }

    fn apply(&self, style: &mut CounterStyle) {
        for descriptor in &self.descriptors {
            match descriptor.value.clone() {
                Value::System(_) | Value::SpeakAs => {},
                Value::Symbols(symbols) => style.symbols = symbols,
                Value::AdditiveSymbols(symbols) => style.additive_symbols = symbols,
                Value::Negative(before, after) => style.negative = (before, after),
                Value::Prefix(prefix) => style.prefix = prefix,
                Value::Suffix(suffix) => style.suffix = suffix,
                Value::Range(range) => style.range = range,
                Value::Pad(width, symbol) => style.pad = (width, symbol),
                Value::Fallback(name) => style.fallback = name,
            }
        }
    }
}

impl AuthoredSystem {
    fn counts_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Own(system), Self::Own(other)) => discriminant(system) == discriminant(other),
            (Self::Extends(_), Self::Extends(_)) => true,
            _ => false,
        }
    }
}

impl Descriptor {
    fn parse(name: &str, source: &str) -> Option<Self> {
        let id = CounterStyleDescriptor::named(name)?;
        let mut text = String::new();
        let value = Parser::new(source.trim())
            .parse_entirely(|parser| parse_value(id, parser, &mut text))
            .ok()?;
        Some(Self { id, value, text })
    }
}

/// Reads a name that a page may give to a style of its own.
fn own_name(source: &str) -> Option<CounterStyleName> {
    Parser::new(source)
        .parse_entirely(CounterStyleName::parse)
        .ok()
        .filter(|name| !RESERVED.contains(&name.as_str()))
}

fn parse_value(
    id: CounterStyleDescriptor,
    parser: &mut Parser<'_>,
    text: &mut String,
) -> Result<Value, ParserError> {
    Ok(match id {
        CounterStyleDescriptor::System => Value::System(parse_system(parser, text)?),
        CounterStyleDescriptor::Symbols => {
            let mut symbols = vec![parse_symbol(parser, text)?];
            while !parser.is_exhausted() {
                text.push(' ');
                symbols.push(parse_symbol(parser, text)?);
            }
            Value::Symbols(symbols.into())
        },
        CounterStyleDescriptor::AdditiveSymbols => {
            let mut symbols: Vec<(i32, String)> = Vec::new();
            loop {
                let entry = parse_weighted_symbol(parser, text)?;
                if symbols.last().is_some_and(|last| last.0 <= entry.0) {
                    return Err(ParserError::custom(()));
                }
                symbols.push(entry);
                if parser.is_exhausted() {
                    break;
                }
                parser.expect_comma()?;
                text.push_str(", ");
            }
            Value::AdditiveSymbols(symbols.into())
        },
        CounterStyleDescriptor::Negative => {
            let before = parse_symbol(parser, text)?;
            let after = if parser.is_exhausted() {
                String::new()
            } else {
                text.push(' ');
                parse_symbol(parser, text)?
            };
            Value::Negative(before, after)
        },
        CounterStyleDescriptor::Prefix => Value::Prefix(parse_symbol(parser, text)?),
        CounterStyleDescriptor::Suffix => Value::Suffix(parse_symbol(parser, text)?),
        CounterStyleDescriptor::Range => Value::Range(parse_range(parser, text)?),
        CounterStyleDescriptor::Pad => {
            let (width, symbol) = parse_weighted_symbol(parser, text)?;
            Value::Pad(width.unsigned_abs() as usize, symbol)
        },
        CounterStyleDescriptor::SpeakAs => {
            let name = parser.expect_ident_cloned()?;
            match ["auto", "bullets", "numbers", "words", "spell-out"]
                .iter()
                .find(|keyword| name.eq_ignore_ascii_case(keyword))
            {
                Some(keyword) => text.push_str(keyword),
                None => write_display(
                    text,
                    CounterStyleName::new(&name).ok_or_else(|| ParserError::custom(()))?,
                ),
            }
            Value::SpeakAs
        },
        CounterStyleDescriptor::Fallback => {
            let name = CounterStyleName::parse(parser)?;
            write_display(text, &name);
            Value::Fallback(name)
        },
    })
}

fn write_display(text: &mut String, value: impl std::fmt::Display) {
    write!(text, "{value}").expect("writing to a string succeeds");
}

fn parse_system(
    parser: &mut Parser<'_>,
    text: &mut String,
) -> Result<AuthoredSystem, ParserError> {
    let keyword = parser.expect_ident_cloned()?;
    if keyword.eq_ignore_ascii_case("extends") {
        let name = CounterStyleName::parse(parser)?;
        write_display(text, format_args!("extends {name}"));
        return Ok(AuthoredSystem::Extends(name));
    }
    let mut system = System::named(&keyword).ok_or_else(|| ParserError::custom(()))?;
    text.push_str(system.keyword());
    if let System::Fixed(first) = &mut system
        && !parser.is_exhausted()
    {
        *first = parse_integer(parser)?;
        write_display(text, format_args!(" {first}"));
    }
    Ok(AuthoredSystem::Own(system))
}

fn parse_symbol(
    parser: &mut Parser<'_>,
    text: &mut String,
) -> Result<String, ParserError> {
    match parser.next()?.clone() {
        Token::QuotedString(value) => {
            cssparser::serialize_string(&value, text).expect("writing to a string succeeds");
            Ok(value.to_string())
        },
        Token::Ident(value) if crate::values::counters::counter_name(&value)
                || value.eq_ignore_ascii_case("none") => {
            cssparser::serialize_identifier(&value, text).expect("writing to a string succeeds");
            Ok(value.to_string())
        },
        _ => Err(ParserError::custom(())),
    }
}

fn parse_weighted_symbol(
    parser: &mut Parser<'_>,
    text: &mut String,
) -> Result<(i32, String), ParserError> {
    let mut symbol_text = String::new();
    let leading = parser.try_parse(parse_integer).ok();
    let symbol = parse_symbol(parser, &mut symbol_text)?;
    let weight = match leading {
        Some(weight) => weight,
        None => parse_integer(parser)?,
    };
    if weight < 0 {
        return Err(ParserError::custom(()));
    }
    write_display(text, format_args!("{weight} {symbol_text}"));
    Ok((weight, symbol))
}

fn parse_range(
    parser: &mut Parser<'_>,
    text: &mut String,
) -> Result<Bounds, ParserError> {
    if parser
        .try_parse(|parser| parser.expect_ident_matching("auto"))
        .is_ok()
    {
        text.push_str("auto");
        return Ok(Bounds::Auto);
    }
    let mut ranges = Vec::new();
    loop {
        let low = parse_bound(parser, text, i32::MIN)?;
        text.push(' ');
        let high = parse_bound(parser, text, i32::MAX)?;
        if low > high {
            return Err(ParserError::custom(()));
        }
        ranges.push((low, high));
        if parser.is_exhausted() {
            return Ok(Bounds::Ranges(ranges));
        }
        parser.expect_comma()?;
        text.push_str(", ");
    }
}

fn parse_bound(
    parser: &mut Parser<'_>,
    text: &mut String,
    infinite: i32,
) -> Result<i32, ParserError> {
    if parser
        .try_parse(|parser| parser.expect_ident_matching("infinite"))
        .is_ok()
    {
        text.push_str("infinite");
        return Ok(infinite);
    }
    let value = parse_integer(parser)?;
    write_display(text, value);
    Ok(value)
}

pub(super) fn parse_predefined(source: &str) -> Vec<CounterStyleRule> {
    block_items(source, BlockScope::Sheet)
        .into_iter()
        .filter_map(|item| match item {
            BlockItem::Rule { prelude, body } => {
                let name = prelude.strip_prefix("@counter-style ")?.trim();
                Some(CounterStyleRule::with_name(
                    CounterStyleName(name.to_owned().into()),
                    body,
                ))
            },
            _ => None,
        })
        .map(|mut rule| {
            if let Some(algorithm) = Algorithm::for_predefined(rule.name.as_str()) {
                for descriptor in &mut rule.descriptors {
                    if let Value::System(system) = &mut descriptor.value {
                        *system = AuthoredSystem::Own(System::Algorithm(algorithm));
                    }
                }
            }
            rule
        })
        .collect()
}

pub(super) struct Resolver<'a> {
    rules: &'a HashMap<&'a str, &'a CounterStyleRule>,
    active: Vec<&'a str>,
    cyclic: Vec<&'a str>,
    resolved: HashMap<Box<str>, CounterStyle>,
}

impl<'a> Resolver<'a> {
    pub(super) fn new(rules: &'a HashMap<&'a str, &'a CounterStyleRule>) -> Self {
        Self {
            rules,
            active: Vec::new(),
            cyclic: Vec::new(),
            resolved: HashMap::new(),
        }
    }

    pub(super) fn resolve(&mut self, name: &str) -> CounterStyle {
        if let Some(style) = self.resolved.get(name) {
            return style.clone();
        }
        let known = self.rules.get_key_value(name);
        let Some((&name, &rule)) = known.filter(|_| self.active.len() < MAX_EXTENDS_DEPTH) else {
            return self.resolve("decimal");
        };
        let mut style = match rule.system() {
            AuthoredSystem::Own(system) => CounterStyle::initial(*system),
            AuthoredSystem::Extends(base) => {
                self.active.push(name);
                let base = base.as_str();
                let mut inherited = None;
                if let Some(start) = self.active.iter().position(|active| *active == base) {
                    self.cyclic.extend_from_slice(&self.active[start..]);
                } else {
                    inherited = Some(self.resolve(base));
                }
                self.active.pop();
                match inherited {
                    Some(style) if !self.cyclic.contains(&name) => style,
                    _ => self.resolve("decimal"),
                }
            },
        };
        rule.apply(&mut style);
        self.resolved.insert(name.into(), style.clone());
        style
    }

    pub(super) fn finish(self) -> HashMap<Box<str>, CounterStyle> {
        self.resolved
    }
}
