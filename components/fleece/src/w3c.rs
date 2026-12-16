/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! W3C Web Annotation JSON for Fleece's selector values (feature `wire`).
//!
//! Fleece owns the selector values and this typed projection; the Annotation,
//! SpecificResource and JSON-LD envelope stay with the caller (the 2026-09-05
//! preservation contract). These types carry the `type` member, the RFC 5147
//! `char=a,b` fragment value and `conformsTo`. Mere's eidetic bridge stores
//! them through `serde_json::Value`, so the stored form has alphabetical keys
//! (`tests/w3c_selectors.rs` pins it); serializing a struct directly yields
//! declaration order instead, with different bytes and a different hash.

use serde::{Deserialize, Serialize};

use crate::{RFC5147_CONFORMS_TO, TextAnchor};

/// The `type` of a [`TextPositionSelector`].
pub const TEXT_POSITION_SELECTOR: &str = "TextPositionSelector";
/// The `type` of a [`TextQuoteSelector`].
pub const TEXT_QUOTE_SELECTOR: &str = "TextQuoteSelector";
/// The `type` of a [`FragmentSelector`].
pub const FRAGMENT_SELECTOR: &str = "FragmentSelector";

/// W3C `TextPositionSelector`: a half-open code-point range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextPositionSelector {
    #[serde(rename = "type")]
    pub selector_type: String,
    pub start: u64,
    pub end: u64,
}

/// W3C `TextQuoteSelector`: the exact text with adjacent context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextQuoteSelector {
    #[serde(rename = "type")]
    pub selector_type: String,
    pub exact: String,
    pub prefix: String,
    pub suffix: String,
}

/// W3C `FragmentSelector` holding an RFC 5147 character range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FragmentSelector {
    #[serde(rename = "type")]
    pub selector_type: String,
    pub value: String,
    #[serde(rename = "conformsTo")]
    pub conforms_to: String,
}

/// Why a W3C selector does not lower to Fleece's values.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SelectorError {
    /// The `type` member names a different selector.
    WrongType {
        /// The `type` this conversion accepts.
        expected: &'static str,
        /// The `type` the selector carried.
        found: String,
    },
    /// The fragment conforms to something other than RFC 5147.
    NotRfc5147(String),
    /// The fragment value is not an RFC 5147 `char=a,b` range.
    BadFragment(String),
    /// The fragment and position selectors name different ranges.
    RangesDisagree,
}

impl std::fmt::Display for SelectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongType { expected, found } => {
                write!(f, "expected a {expected}, found type {found:?}")
            },
            Self::NotRfc5147(found) => write!(f, "fragment conformsTo {found:?} is not RFC 5147"),
            Self::BadFragment(value) => {
                write!(f, "fragment {value:?} is not an RFC 5147 char range")
            },
            Self::RangesDisagree => f.write_str("fragment and text-position selectors disagree"),
        }
    }
}

impl std::error::Error for SelectorError {}

fn expect_type(found: &str, expected: &'static str) -> Result<(), SelectorError> {
    if found == expected {
        Ok(())
    } else {
        Err(SelectorError::WrongType {
            expected,
            found: found.to_owned(),
        })
    }
}

impl From<crate::TextPositionSelector> for TextPositionSelector {
    fn from(value: crate::TextPositionSelector) -> Self {
        Self {
            selector_type: TEXT_POSITION_SELECTOR.to_owned(),
            start: value.start,
            end: value.end,
        }
    }
}

impl TryFrom<TextPositionSelector> for crate::TextPositionSelector {
    type Error = SelectorError;
    fn try_from(value: TextPositionSelector) -> Result<Self, SelectorError> {
        expect_type(&value.selector_type, TEXT_POSITION_SELECTOR)?;
        Ok(Self {
            start: value.start,
            end: value.end,
        })
    }
}

impl From<crate::TextQuoteSelector> for TextQuoteSelector {
    fn from(value: crate::TextQuoteSelector) -> Self {
        Self {
            selector_type: TEXT_QUOTE_SELECTOR.to_owned(),
            exact: value.exact,
            prefix: value.prefix,
            suffix: value.suffix,
        }
    }
}

impl TryFrom<TextQuoteSelector> for crate::TextQuoteSelector {
    type Error = SelectorError;
    fn try_from(value: TextQuoteSelector) -> Result<Self, SelectorError> {
        expect_type(&value.selector_type, TEXT_QUOTE_SELECTOR)?;
        Ok(Self {
            exact: value.exact,
            prefix: value.prefix,
            suffix: value.suffix,
        })
    }
}

impl From<crate::FragmentSelector> for FragmentSelector {
    fn from(value: crate::FragmentSelector) -> Self {
        Self {
            selector_type: FRAGMENT_SELECTOR.to_owned(),
            value: value.value(),
            conforms_to: RFC5147_CONFORMS_TO.to_owned(),
        }
    }
}

impl TryFrom<FragmentSelector> for crate::FragmentSelector {
    type Error = SelectorError;
    fn try_from(value: FragmentSelector) -> Result<Self, SelectorError> {
        expect_type(&value.selector_type, FRAGMENT_SELECTOR)?;
        if value.conforms_to != RFC5147_CONFORMS_TO {
            return Err(SelectorError::NotRfc5147(value.conforms_to));
        }
        Self::parse(&value.value).ok_or(SelectorError::BadFragment(value.value))
    }
}

/// The sibling position, quote and fragment selectors for one anchor, in the
/// order Fleece's `text/plain` profile writes them.
pub fn anchor_selectors(
    anchor: &TextAnchor,
) -> (TextPositionSelector, TextQuoteSelector, FragmentSelector) {
    let fragment = crate::FragmentSelector::new(anchor.position.start, anchor.position.end);
    (
        anchor.position.into(),
        anchor.quote.clone().into(),
        fragment.into(),
    )
}

/// Lower sibling selectors back to an anchor, refusing a fragment whose range
/// differs from the position selector's.
///
/// # Errors
///
/// A [`SelectorError`] for a wrong `type`, a non-RFC 5147 or malformed
/// fragment, or ranges that disagree.
pub fn anchor_from_selectors(
    position: TextPositionSelector,
    quote: TextQuoteSelector,
    fragment: FragmentSelector,
) -> Result<TextAnchor, SelectorError> {
    let position = crate::TextPositionSelector::try_from(position)?;
    let quote = crate::TextQuoteSelector::try_from(quote)?;
    let fragment = crate::FragmentSelector::try_from(fragment)?;
    if fragment.start != position.start || fragment.end != position.end {
        return Err(SelectorError::RangesDisagree);
    }
    Ok(TextAnchor { position, quote })
}
