// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! CSS Writing Modes 4 glyph orientation values.

use std::{fmt, str::FromStr};

use super::super::{ParseError, keyword_value};

keyword_value! {
    /// `text-orientation`: glyph orientation in vertical typographic mode.
    pub enum TextOrientation {
        Mixed => "mixed",
        Upright => "upright",
        Sideways => "sideways",
    }
}

/// `text-combine-upright: none | all | digits <integer [2,4]>?`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TextCombineUpright {
    None,
    All,
    /// Combine runs of at most this many ASCII digits.
    Digits(u8),
}

impl FromStr for TextCombineUpright {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let mut words = input.split_ascii_whitespace();
        let keyword = words.next().map(str::to_ascii_lowercase);
        let count = words.next();
        if words.next().is_some() {
            return Err(ParseError::expected("text-combine-upright"));
        }
        match (keyword.as_deref(), count) {
            (Some("none"), None) => Ok(Self::None),
            (Some("all"), None) => Ok(Self::All),
            (Some("digits"), None) => Ok(Self::Digits(2)),
            (Some("digits"), Some(count)) => match count.parse::<u8>() {
                Ok(count @ 2..=4) => Ok(Self::Digits(count)),
                _ => Err(ParseError::expected("an integer from 2 to 4")),
            },
            _ => Err(ParseError::expected("text-combine-upright")),
        }
    }
}

impl fmt::Display for TextCombineUpright {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::All => formatter.write_str("all"),
            // Shortest serialization: 2 is the default count.
            Self::Digits(2) => formatter.write_str("digits"),
            Self::Digits(count) => write!(formatter, "digits {count}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_combine_upright_parses_the_level_four_grammar() {
        assert_eq!("none".parse(), Ok(TextCombineUpright::None));
        assert_eq!("ALL".parse(), Ok(TextCombineUpright::All));
        assert_eq!("digits".parse(), Ok(TextCombineUpright::Digits(2)));
        assert_eq!("digits 4".parse(), Ok(TextCombineUpright::Digits(4)));
        assert!("digits 5".parse::<TextCombineUpright>().is_err());
        assert!("digits 1".parse::<TextCombineUpright>().is_err());
        assert!("all 2".parse::<TextCombineUpright>().is_err());
        assert_eq!(TextCombineUpright::Digits(3).to_string(), "digits 3");
        assert_eq!(TextCombineUpright::Digits(2).to_string(), "digits");
    }

    #[test]
    fn text_orientation_keywords_round_trip() {
        for keyword in ["mixed", "upright", "sideways"] {
            let value: TextOrientation = keyword.parse().expect("keyword");
            assert_eq!(value.to_string(), keyword);
        }
        assert!("sideways-right".parse::<TextOrientation>().is_err());
    }
}
