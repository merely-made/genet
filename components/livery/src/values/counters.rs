use std::{fmt, str::FromStr};

use cssparser::Parser;

use super::ParseError;

#[derive(Clone, Debug, PartialEq)]
pub struct CounterOperation {
    pub name: String,
    pub value: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CounterStart {
    Value(i32),
    Reversed(Option<i32>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CounterInstance {
    pub name: String,
    pub start: CounterStart,
}

pub(super) fn counter_name(name: &str) -> bool {
    ![
        "none",
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "default",
    ]
    .iter()
    .any(|keyword| name.eq_ignore_ascii_case(keyword))
}

fn parse_list<T>(
    source: &str,
    mut item: impl FnMut(&mut Parser<'_>) -> Result<T, ParseError>,
) -> Result<Vec<T>, ParseError> {
    let mut parser = Parser::new(source);
    if parser
        .try_parse(|p| p.expect_ident_matching("none"))
        .is_ok()
    {
        parser
            .expect_exhausted()
            .map_err(|_| ParseError::expected("none"))?;
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    while !parser.is_exhausted() {
        result.push(item(&mut parser)?);
    }
    if result.is_empty() {
        Err(ParseError::expected("counter operation"))
    } else {
        Ok(result)
    }
}

fn parse_name(parser: &mut Parser<'_>) -> Result<String, ParseError> {
    parser
        .expect_ident_cloned()
        .ok()
        .filter(|name| counter_name(name))
        .map(|name| name.to_string())
        .ok_or_else(|| ParseError::expected("counter name"))
}

fn parse_operation(
    parser: &mut Parser<'_>,
    default: i32,
) -> Result<CounterOperation, ParseError> {
    let name = parse_name(parser)?;
    let value = parser.try_parse(|p| p.expect_integer()).unwrap_or(default);
    Ok(CounterOperation { name, value })
}

fn parse_instance(parser: &mut Parser<'_>) -> Result<CounterInstance, ParseError> {
    if parser
        .try_parse(|p| p.expect_function_matching("reversed"))
        .is_err()
    {
        let CounterOperation { name, value } = parse_operation(parser, 0)?;
        return Ok(CounterInstance {
            name,
            start: CounterStart::Value(value),
        });
    }
    let name = parser
        .parse_nested_block(|p| {
            let name = parse_name(p).map_err(|_| cssparser::ParseError::<()>::custom(()))?;
            p.expect_exhausted()?;
            Ok::<_, cssparser::ParseError<()>>(name)
        })
        .map_err(|_| ParseError::expected("reversed(counter name)"))?;
    let start = parser.try_parse(|p| p.expect_integer()).ok();
    Ok(CounterInstance {
        name,
        start: CounterStart::Reversed(start),
    })
}

fn write_list<T>(
    items: &[T],
    formatter: &mut fmt::Formatter<'_>,
    mut item: impl FnMut(&T, &mut fmt::Formatter<'_>) -> fmt::Result,
) -> fmt::Result {
    if items.is_empty() {
        return formatter.write_str("none");
    }
    for (index, entry) in items.iter().enumerate() {
        if index > 0 {
            formatter.write_str(" ")?;
        }
        item(entry, formatter)?;
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CounterReset(pub Vec<CounterInstance>);

impl FromStr for CounterReset {
    type Err = ParseError;
    fn from_str(source: &str) -> Result<Self, Self::Err> {
        parse_list(source, parse_instance).map(Self)
    }
}

impl fmt::Display for CounterReset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_list(&self.0, f, |instance, f| match instance.start {
            CounterStart::Value(value) => {
                cssparser::serialize_identifier(&instance.name, f)?;
                write!(f, " {value}")
            },
            CounterStart::Reversed(start) => {
                f.write_str("reversed(")?;
                cssparser::serialize_identifier(&instance.name, f)?;
                f.write_str(")")?;
                match start {
                    Some(value) => write!(f, " {value}"),
                    None => Ok(()),
                }
            },
        })
    }
}

macro_rules! counter_property {
    ($name:ident, $default:expr) => {
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name(pub Vec<CounterOperation>);

        impl FromStr for $name {
            type Err = ParseError;
            fn from_str(source: &str) -> Result<Self, Self::Err> {
                parse_list(source, |parser| parse_operation(parser, $default)).map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_list(&self.0, f, |operation, f| {
                    cssparser::serialize_identifier(&operation.name, f)?;
                    write!(f, " {}", operation.value)
                })
            }
        }
    };
}

counter_property!(CounterIncrement, 1);
counter_property!(CounterSet, 0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_limits_clamp_at_the_declared_implementation_range() {
        assert_eq!(
            "n 99999999999999999999".parse::<CounterSet>().unwrap().0[0].value,
            i32::MAX
        );
        assert_eq!(
            "n -99999999999999999999".parse::<CounterSet>().unwrap().0[0].value,
            i32::MIN
        );
    }

    #[test]
    fn default_values_duplicates_and_escaped_names_round_trip() {
        assert_eq!(
            "chapter section -2 chapter 4"
                .parse::<CounterReset>()
                .unwrap()
                .to_string(),
            "chapter 0 section -2 chapter 4"
        );
        assert_eq!(
            "chapter section -2"
                .parse::<CounterIncrement>()
                .unwrap()
                .to_string(),
            "chapter 1 section -2"
        );
        assert_eq!(
            "chapter".parse::<CounterSet>().unwrap().to_string(),
            "chapter 0"
        );
        assert_eq!(
            "a REVERSED(b) reversed(c) 4"
                .parse::<CounterReset>()
                .unwrap()
                .to_string(),
            "a 0 reversed(b) reversed(c) 4"
        );
        assert!("reversed(a)".parse::<CounterIncrement>().is_err());
        let escaped: CounterReset = r"\31 name 2".parse().unwrap();
        assert_eq!(
            escaped.to_string().parse::<CounterReset>().unwrap(),
            escaped
        );
        assert_eq!(
            "NONE".parse::<CounterReset>().unwrap(),
            CounterReset::default()
        );
        for invalid in [
            "",
            "none chapter",
            "chapter none",
            "chapter 1.5",
            "chapter 2px",
            "default",
            "reversed()",
            "reversed(chapter 2)",
            "reversed(none)",
            "inherit",
            "chapter initial",
        ] {
            assert!(invalid.parse::<CounterReset>().is_err(), "{invalid}");
        }
    }
}
