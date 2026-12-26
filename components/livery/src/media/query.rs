use std::fmt;

use cssparser::{Delimiter, Parser, serialize_identifier};

use super::Device;
use crate::conditions::{Condition, takes};
use crate::values::{FontLengths, RelativeLengthEnvironment};

type Error = cssparser::ParseError<()>;

const RESERVED: [&str; 5] = ["and", "layer", "not", "only", "or"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Qualifier {
    Not,
    Only,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaQuery {
    qualifier: Option<Qualifier>,
    media_type: String,
    condition: Option<Condition<Device>>,
    malformed: bool,
}

impl MediaQuery {
    fn malformed() -> Self {
        Self {
            qualifier: Some(Qualifier::Not),
            media_type: "all".to_owned(),
            condition: None,
            malformed: true,
        }
    }

    fn read(input: &mut Parser<'_>) -> Result<Self, Error> {
        let condition = input.try_parse(|input| {
            let condition = Condition::read(input)?;
            input.expect_exhausted()?;
            Ok::<_, Error>(condition)
        });
        if let Ok(condition) = condition {
            return Ok(Self {
                qualifier: None,
                media_type: "all".to_owned(),
                condition: Some(condition),
                malformed: false,
            });
        }
        let qualifier = if takes(input, "not") {
            Some(Qualifier::Not)
        } else {
            takes(input, "only").then_some(Qualifier::Only)
        };
        let media_type = input.expect_ident()?.to_ascii_lowercase();
        if RESERVED.contains(&media_type.as_str()) {
            return Err(Error::custom(()));
        }
        let condition = takes(input, "and")
            .then(|| Condition::read_without_or(input))
            .transpose()?;
        Ok(Self {
            qualifier,
            media_type,
            condition,
            malformed: false,
        })
    }

    pub fn matches(&self, device: &Device) -> bool {
        let of_type = self.media_type == "all" || self.media_type == device.media_type.name();
        let condition = self.condition.as_ref().filter(|_| of_type);
        let holds = match condition {
            Some(condition) => {
                let font = FontLengths::of_size(FontLengths::INITIAL_SIZE).assumed();
                let environment = RelativeLengthEnvironment::viewport(device.viewport_sizes)
                    .with_font(font)
                    .with_root_font(font);
                condition.holds(device, environment)
            },
            None => Some(of_type),
        };
        holds.is_some_and(|holds| holds != (self.qualifier == Some(Qualifier::Not)))
    }

    pub fn is_malformed(&self) -> bool {
        self.malformed
    }
}

impl fmt::Display for MediaQuery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.qualifier {
            Some(Qualifier::Not) => formatter.write_str("not ")?,
            Some(Qualifier::Only) => formatter.write_str("only ")?,
            None => {
                if let Some(condition) = &self.condition
                    && self.media_type == "all"
                {
                    return condition.fmt(formatter);
                }
            },
        }
        serialize_identifier(&self.media_type, formatter)?;
        match &self.condition {
            Some(condition) => write!(formatter, " and {condition}"),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaQueryList(Vec<MediaQuery>);

impl MediaQueryList {
    pub fn parse(source: &str) -> Self {
        let mut input = Parser::new(source);
        let mut queries = Vec::new();
        if input.is_exhausted() {
            return Self(queries);
        }
        loop {
            let query = input
                .parse_until_before(Delimiter::Comma, MediaQuery::read)
                .unwrap_or_else(|_| MediaQuery::malformed());
            queries.push(query);
            if input.expect_comma().is_err() {
                return Self(queries);
            }
        }
    }

    pub fn matches(&self, device: &Device) -> bool {
        self.0.is_empty() || self.0.iter().any(|query| query.matches(device))
    }

    pub fn queries(&self) -> &[MediaQuery] {
        &self.0
    }

    pub fn is_malformed(&self) -> bool {
        self.0.iter().any(MediaQuery::is_malformed)
    }
}

impl fmt::Display for MediaQueryList {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, query) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            query.fmt(formatter)?;
        }
        Ok(())
    }
}
