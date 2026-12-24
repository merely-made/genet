use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, LazyLock};

use cssparser::{Parser, Token};

use super::{Integer, NumericKind, ParseError};

mod algorithms;
mod generate;
mod rule;

use algorithms::Algorithm;
use generate::Bounds;
pub use rule::{CounterStyleDescriptor, CounterStyleRule};

const MAX_REPRESENTATION: usize = 120;

type ParserError = cssparser::ParseError<()>;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CounterStyleName(Cow<'static, str>);

impl CounterStyleName {
    pub const DECIMAL: Self = Self(Cow::Borrowed("decimal"));
    pub const DISC: Self = Self(Cow::Borrowed("disc"));

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn new(name: &str) -> Option<Self> {
        if !super::counters::counter_name(name) {
            return None;
        }
        let lowered = name.to_ascii_lowercase();
        let predefined = PREDEFINED_NAMES.contains(lowered.as_str());
        Some(Self(Cow::Owned(if predefined {
            lowered
        } else {
            name.to_owned()
        })))
    }

    fn parse(parser: &mut Parser<'_>) -> Result<Self, ParserError> {
        let name = parser.expect_ident_cloned()?;
        Self::new(&name).ok_or_else(|| ParserError::custom(()))
    }
}

impl fmt::Display for CounterStyleName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        cssparser::serialize_identifier(&self.0, formatter)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum System {
    Cyclic,
    Numeric,
    Alphabetic,
    Symbolic,
    Additive,
    Fixed(i32),
    Algorithm(Algorithm),
}

impl System {
    fn minimum_symbols(self) -> usize {
        match self {
            Self::Numeric | Self::Alphabetic => 2,
            _ => 1,
        }
    }

    fn keyword(self) -> &'static str {
        match self {
            Self::Cyclic => "cyclic",
            Self::Numeric | Self::Algorithm(_) => "numeric",
            Self::Alphabetic => "alphabetic",
            Self::Symbolic => "symbolic",
            Self::Additive => "additive",
            Self::Fixed(_) => "fixed",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [
            Self::Cyclic,
            Self::Numeric,
            Self::Alphabetic,
            Self::Symbolic,
            Self::Additive,
            Self::Fixed(1),
        ]
        .into_iter()
        .find(|system| name.eq_ignore_ascii_case(system.keyword()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CounterStyle {
    system: System,
    symbols: Arc<[String]>,
    additive_symbols: Arc<[(i32, String)]>,
    negative: (String, String),
    prefix: String,
    suffix: String,
    range: Bounds,
    pad: (usize, String),
    fallback: CounterStyleName,
}

impl CounterStyle {
    fn initial(system: System) -> Self {
        Self {
            system,
            symbols: Arc::default(),
            additive_symbols: Arc::default(),
            negative: ("-".to_owned(), String::new()),
            prefix: String::new(),
            suffix: ". ".to_owned(),
            range: Bounds::Auto,
            pad: (0, String::new()),
            fallback: CounterStyleName::DECIMAL,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnonymousCounterStyle(CounterStyle);

impl AnonymousCounterStyle {
    fn parse(parser: &mut Parser<'_>) -> Result<Self, ParserError> {
        let system = parser
            .try_parse(|parser| {
                let name = parser.expect_ident_cloned()?;
                System::named(&name)
                    .filter(|system| *system != System::Additive)
                    .ok_or_else(|| ParserError::custom(()))
            })
            .unwrap_or(System::Symbolic);
        let mut symbols = Vec::new();
        while !parser.is_exhausted() {
            symbols.push(parser.expect_string_cloned()?.to_string());
        }
        if symbols.len() < system.minimum_symbols() {
            return Err(ParserError::custom(()));
        }
        Ok(Self(CounterStyle {
            symbols: symbols.into(),
            suffix: " ".to_owned(),
            ..CounterStyle::initial(system)
        }))
    }
}

impl fmt::Display for AnonymousCounterStyle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("symbols(")?;
        let mut separator = "";
        if self.0.system != System::Symbolic {
            formatter.write_str(self.0.system.keyword())?;
            separator = " ";
        }
        for symbol in self.0.symbols.iter() {
            formatter.write_str(separator)?;
            cssparser::serialize_string(symbol, formatter)?;
            separator = " ";
        }
        formatter.write_str(")")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CounterStyleReference {
    Named(CounterStyleName),
    Symbols(Arc<AnonymousCounterStyle>),
}

impl CounterStyleReference {
    pub const DECIMAL: Self = Self::Named(CounterStyleName::DECIMAL);
    pub const DISC: Self = Self::Named(CounterStyleName::DISC);

    pub(crate) fn parse(parser: &mut Parser<'_>) -> Result<Self, ParserError> {
        if let Ok(name) = parser.try_parse(CounterStyleName::parse) {
            return Ok(Self::Named(name));
        }
        parser.expect_function_matching("symbols")?;
        parser
            .parse_nested_block(AnonymousCounterStyle::parse)
            .map(|style| Self::Symbols(Arc::new(style)))
    }
}

impl fmt::Display for CounterStyleReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => name.fmt(formatter),
            Self::Symbols(style) => style.fmt(formatter),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ListStyleType {
    None,
    Style(CounterStyleReference),
    String(String),
}

impl ListStyleType {
    pub const DISC: Self = Self::Style(CounterStyleReference::DISC);
    pub const DECIMAL: Self = Self::Style(CounterStyleReference::DECIMAL);

    fn parse(parser: &mut Parser<'_>) -> Result<Self, ParserError> {
        if parser
            .try_parse(|parser| parser.expect_ident_matching("none"))
            .is_ok()
        {
            return Ok(Self::None);
        }
        if let Ok(value) = parser.try_parse(|parser| parser.expect_string_cloned()) {
            return Ok(Self::String(value.to_string()));
        }
        CounterStyleReference::parse(parser).map(Self::Style)
    }
}

impl FromStr for ListStyleType {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Parser::new(input)
            .parse_entirely(Self::parse)
            .map_err(|_| ParseError::expected("a counter style, a string or none"))
    }
}

impl fmt::Display for ListStyleType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Style(style) => style.fmt(formatter),
            Self::String(value) => cssparser::serialize_string(value, formatter),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CounterStyles {
    styles: HashMap<Box<str>, CounterStyle>,
}

const PREDEFINED_SOURCE: &str = include_str!("counter_style/predefined.css");

impl Default for CounterStyles {
    fn default() -> Self {
        PREDEFINED.as_ref().clone()
    }
}

static PREDEFINED_NAMES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    PREDEFINED_SOURCE
        .lines()
        .filter_map(|line| line.strip_prefix("@counter-style ")?.strip_suffix(" {"))
        .collect()
});

static PREDEFINED_RULES: LazyLock<Vec<CounterStyleRule>> =
    LazyLock::new(|| rule::parse_predefined(PREDEFINED_SOURCE));

static PREDEFINED: LazyLock<Arc<CounterStyles>> =
    LazyLock::new(|| Arc::new(CounterStyles::resolve(PREDEFINED_RULES.iter())));

impl CounterStyles {
    pub fn predefined() -> Arc<Self> {
        PREDEFINED.clone()
    }

    pub fn with_rules<'a>(rules: impl IntoIterator<Item = &'a CounterStyleRule>) -> Arc<Self> {
        let mut rules = rules.into_iter().peekable();
        if rules.peek().is_none() {
            return Self::predefined();
        }
        Arc::new(Self::resolve(PREDEFINED_RULES.iter().chain(rules)))
    }

    fn resolve<'a>(rules: impl Iterator<Item = &'a CounterStyleRule>) -> Self {
        let rules = rules
            .filter(|rule| rule.defines_a_style())
            .map(|rule| (rule.name().as_str(), rule))
            .collect::<HashMap<_, _>>();
        let mut resolver = rule::Resolver::new(&rules);
        for name in rules.keys() {
            resolver.resolve(name);
        }
        Self {
            styles: resolver.finish(),
        }
    }

    fn get(&self, name: &CounterStyleName) -> &CounterStyle {
        self.styles
            .get(name.as_str())
            .unwrap_or_else(|| &self.styles["decimal"])
    }

    fn style<'a>(&'a self, reference: &'a CounterStyleReference) -> &'a CounterStyle {
        match reference {
            CounterStyleReference::Named(name) => self.get(name),
            CounterStyleReference::Symbols(style) => &style.0,
        }
    }

    pub fn representation(&self, reference: &CounterStyleReference, value: i32) -> String {
        generate::representation(self, self.style(reference), value)
    }

    pub fn marker(&self, list_style: &ListStyleType, value: i32) -> Option<String> {
        match list_style {
            ListStyleType::None => None,
            ListStyleType::String(text) => Some(text.clone()),
            ListStyleType::Style(reference) => {
                let style = self.style(reference);
                Some(format!(
                    "{}{}{}",
                    style.prefix,
                    self.representation(reference, value),
                    style.suffix
                ))
            },
        }
    }
}

fn parse_integer(parser: &mut Parser<'_>) -> Result<i32, ParserError> {
    if let Ok(value) = parser.try_parse(|parser| parser.expect_integer()) {
        return Ok(value);
    }
    let start = parser.position();
    let Token::Function(_) = parser.next()?.clone() else {
        return Err(ParserError::custom(()));
    };
    parser.parse_nested_block(|parser| {
        while parser.next().is_ok() {}
        Ok::<_, ParserError>(())
    })?;
    super::calc::used_constant(parser.slice_from(start), NumericKind::Number)
        .map(|value| Integer::Math(value).value())
        .ok_or_else(|| ParserError::custom(()))
}

#[cfg(test)]
mod tests;
