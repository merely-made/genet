use std::fmt;

use cssparser::{Parser, Token};

use super::{LengthPercentage, ParseError};

mod areas;
mod line;
mod shorthand;
mod track;

pub use areas::{GridAreas, GridTemplateAreas, NamedArea};
pub use line::GridLine;
pub use shorthand::{
    GridParts, GridTemplateParts, computed_grid_shorthand, parse_placement, serialize_placement,
};
pub use track::{
    GridAutoTracks, GridTemplate, LineNameListEntry, RepeatCount, TrackBreadth, TrackListEntry,
    TrackSize,
};

pub type GridIdent = Box<str>;

pub(super) type TokenResult<T> = Result<T, cssparser::ParseError<()>>;

pub(super) fn invalid<T>() -> TokenResult<T> {
    Err(cssparser::ParseError::custom(()))
}

pub(super) fn parse_whole<T>(
    input: &str,
    expected: &'static str,
    parse: impl for<'i> FnOnce(&mut Parser<'i>) -> TokenResult<T>,
) -> Result<T, ParseError> {
    let mut parser = Parser::new(input);
    parser
        .parse_entirely(parse)
        .map_err(|_| ParseError::expected(expected))
}

const CSS_WIDE: [&str; 6] = [
    "initial",
    "inherit",
    "unset",
    "default",
    "revert",
    "revert-layer",
];

pub(super) fn custom_ident(name: &str, excluded: &[&str]) -> Option<GridIdent> {
    let reserved = CSS_WIDE
        .iter()
        .chain(excluded)
        .any(|keyword| name.eq_ignore_ascii_case(keyword));
    (!reserved).then(|| name.into())
}

pub(super) fn write_ident(formatter: &mut fmt::Formatter<'_>, name: &str) -> fmt::Result {
    cssparser::serialize_identifier(name, formatter)
}

pub(super) fn length_percentage<'i>(input: &mut Parser<'i>) -> TokenResult<LengthPercentage> {
    let start = input.position();
    let token = input.next()?.clone();
    match token {
        Token::Function(_) => input.parse_nested_block(|block| {
            while block.next().is_ok() {}
            Ok(())
        })?,
        Token::Dimension { .. } | Token::Percentage { .. } | Token::Number { .. } => {},
        _ => return invalid(),
    }
    input
        .slice_from(start)
        .trim()
        .parse::<LengthPercentage>()
        .or_else(|_| invalid())
}

pub(super) fn is_negative(value: LengthPercentage) -> bool {
    match value {
        LengthPercentage::Length(length) => length.value < 0.0,
        LengthPercentage::Percentage(percentage) => percentage < 0.0,
        _ => false,
    }
}
