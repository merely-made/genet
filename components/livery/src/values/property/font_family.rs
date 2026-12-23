use super::*;
use cssparser::{Parser, Token, serialize_identifier, serialize_string};

const GENERIC: [&str; 11] = [
    "cursive",
    "fantasy",
    "math",
    "monospace",
    "sans-serif",
    "serif",
    "system-ui",
    "ui-monospace",
    "ui-rounded",
    "ui-sans-serif",
    "ui-serif",
];
const SCRIPT_SPECIFIC: [&str; 4] = [
    "generic(fangsong)",
    "generic(kai)",
    "generic(khmer-mul)",
    "generic(nastaliq)",
];
const RESERVED: [&str; 7] = [
    "default",
    "inherit",
    "initial",
    "revert",
    "revert-layer",
    "revert-rule",
    "unset",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FontFamily {
    UserAgentDefault,
    SystemUi,
    Named(Box<str>),
    List(Box<str>),
}

impl FromStr for FontFamily {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        const EXPECTED: ParseError = ParseError::expected("a list of font family names");
        if input.trim().eq_ignore_ascii_case("depends-on-user-agent") {
            return Ok(Self::UserAgentDefault);
        }
        let mut parser = Parser::new(input);
        let mut families = Vec::new();
        loop {
            families.push(Family::parse(&mut parser).ok_or(EXPECTED)?);
            if parser.is_exhausted() {
                break;
            }
            parser.expect_comma().map_err(|_| EXPECTED)?;
        }
        Ok(match families.as_slice() {
            [Family::Generic("system-ui")] => Self::SystemUi,
            [Family::Generic(name)] => Self::Named((*name).into()),
            [Family::Named(name)] if !starts_with_keyword(name) && !name.contains(SPECIAL) => {
                Self::Named(name.as_str().into())
            },
            families => {
                let names: Vec<_> = families.iter().map(Family::to_string).collect();
                Self::List(names.join(", ").into())
            },
        })
    }
}

impl fmt::Display for FontFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UserAgentDefault => formatter.write_str("depends-on-user-agent"),
            Self::SystemUi => formatter.write_str("system-ui"),
            Self::Named(name) if generic(name).is_some() => formatter.write_str(name),
            Self::Named(name) => write_name(name, formatter),
            Self::List(source) => formatter.write_str(source),
        }
    }
}

const SPECIAL: [char; 5] = [',', '"', '\'', '\\', '\n'];

enum Family {
    Generic(&'static str),
    Named(String),
}

impl Family {
    fn parse(parser: &mut Parser<'_>) -> Option<Self> {
        let first = match parser.next().ok()?.clone() {
            Token::QuotedString(name) => return Some(Self::Named(name.to_string())),
            Token::Function(name) if name.eq_ignore_ascii_case("generic") => {
                let script = parser
                    .parse_nested_block(|arguments| {
                        Ok::<_, cssparser::ParseError<()>>(arguments.expect_ident_cloned()?)
                    })
                    .ok()?;
                return generic(&format!("generic({script})")).map(Self::Generic);
            },
            Token::Ident(name) => name,
            _ => return None,
        };
        if let Some(generic) = generic(&first) {
            return Some(Self::Generic(generic));
        }
        let mut name = first.to_string();
        while let Ok(word) = parser.try_parse(|parser| parser.expect_ident_cloned()) {
            name.push(' ');
            name.push_str(&word);
        }
        listed(&RESERVED, &name)
            .is_none()
            .then_some(Self::Named(name))
    }
}

impl fmt::Display for Family {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Generic(name) => formatter.write_str(name),
            Self::Named(name) => write_name(name, formatter),
        }
    }
}

pub(crate) fn single_family_name(input: &str) -> Option<String> {
    let mut parser = Parser::new(input);
    match Family::parse(&mut parser)? {
        Family::Named(name) if parser.is_exhausted() && !name.is_empty() => Some(name),
        _ => None,
    }
}

pub(crate) fn serialized_family_name(name: &str) -> String {
    Family::Named(name.to_owned()).to_string()
}

fn write_name(name: &str, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    if !starts_with_keyword(name) && name.split(' ').all(is_plain_identifier) {
        formatter.write_str(name)
    } else {
        serialize_string(name, formatter)
    }
}

fn is_plain_identifier(word: &str) -> bool {
    let mut css = String::new();
    !word.is_empty() && serialize_identifier(word, &mut css).is_ok() && css == word
}

fn starts_with_keyword(name: &str) -> bool {
    let first = name.split(' ').next().unwrap_or_default();
    generic(first).is_some() || listed(&RESERVED, name).is_some()
}

fn generic(name: &str) -> Option<&'static str> {
    listed(&GENERIC, name).or_else(|| listed(&SCRIPT_SPECIFIC, name))
}

fn listed(names: &[&'static str], wanted: &str) -> Option<&'static str> {
    names
        .iter()
        .find(|name| name.eq_ignore_ascii_case(wanted))
        .copied()
}
