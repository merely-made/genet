use cssparser::{ParseError as CssParseError, Parser};

use super::relative;
use super::{Color, ColorSpace};

type Failure = CssParseError<()>;

pub fn parse_alpha<'i>(input: &mut Parser<'i>) -> Result<Color, Failure> {
    input.expect_ident_matching("from")?;
    let origin = super::parse::parse_from(input)?;
    let bindings =
        relative::bind(origin, ColorSpace::Srgb, true).ok_or_else(|| cssparser::ParseError::custom(()))?;
    let alpha = if input.try_parse(|nested| nested.expect_delim('/')).is_ok() {
        super::parse::parse_alpha(input, Some(&bindings))?.unwrap_or(f32::NAN)
    } else {
        relative::lookup(&bindings, "alpha").unwrap_or(1.0)
    };
    origin
        .with_alpha(alpha)
        .ok_or_else(|| cssparser::ParseError::custom(()))
}
