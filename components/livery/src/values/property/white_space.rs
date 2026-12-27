use super::*;
use crate::values::read::{keyword, named, take, whole};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WhiteSpaceParts {
    pub collapse: WhiteSpaceCollapse,
    pub wrap: TextWrapMode,
}

const NAMED: [(&str, WhiteSpaceParts); 5] = [
    (
        "normal",
        parts(WhiteSpaceCollapse::Collapse, TextWrapMode::Wrap),
    ),
    (
        "nowrap",
        parts(WhiteSpaceCollapse::Collapse, TextWrapMode::Nowrap),
    ),
    (
        "pre",
        parts(WhiteSpaceCollapse::Preserve, TextWrapMode::Nowrap),
    ),
    (
        "pre-wrap",
        parts(WhiteSpaceCollapse::Preserve, TextWrapMode::Wrap),
    ),
    (
        "pre-line",
        parts(WhiteSpaceCollapse::PreserveBreaks, TextWrapMode::Wrap),
    ),
];

const fn parts(collapse: WhiteSpaceCollapse, wrap: TextWrapMode) -> WhiteSpaceParts {
    WhiteSpaceParts { collapse, wrap }
}

impl FromStr for WhiteSpaceParts {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| {
            let mut alone = None;
            let (mut collapse, mut wrap) = (None, None);
            while !parser.is_exhausted() {
                let known = take(&mut collapse, parser, keyword)
                    || take(&mut wrap, parser, keyword)
                    || take(&mut alone, parser, |parser| named(parser, &NAMED));
                known.then_some(())?;
            }
            match (alone, collapse, wrap) {
                (alone, None, None) => alone,
                (None, collapse, wrap) => Some(parts(
                    collapse.unwrap_or(WhiteSpaceCollapse::Collapse),
                    wrap.unwrap_or(TextWrapMode::Wrap),
                )),
                _ => None,
            }
        })
        .ok_or(ParseError::expected("how white space collapses and wraps"))
    }
}

impl fmt::Display for WhiteSpaceParts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((name, _)) = NAMED.iter().find(|(_, parts)| parts == self) {
            return formatter.write_str(name);
        }
        write!(formatter, "{}", self.collapse)?;
        if self.wrap == TextWrapMode::Nowrap {
            write!(formatter, " {}", self.wrap)?;
        }
        Ok(())
    }
}
