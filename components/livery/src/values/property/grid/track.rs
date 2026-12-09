// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Track sizing functions and track lists (css-grid-2 §7.2, §7.4, §7.6).

use std::{fmt, str::FromStr};

use cssparser::{Parser, Token};

use super::{
    GridIdent, LengthPercentage, ParseError, TokenResult, custom_ident, invalid, is_negative,
    length_percentage, parse_whole, write_ident,
};
use crate::values::format_number;

/// `<track-breadth>`: what one end of a track size can be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackBreadth {
    Auto,
    MinContent,
    MaxContent,
    Fr(f32),
    LengthPercentage(LengthPercentage),
}

/// `<track-size>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackSize {
    Breadth(TrackBreadth),
    MinMax(TrackBreadth, TrackBreadth),
    FitContent(LengthPercentage),
}

/// The first argument of `repeat()`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepeatCount {
    Count(u32),
    AutoFill,
    AutoFit,
}

/// One item of a `<track-list>`: a line-name list, a track, or a repetition
/// whose body holds names and tracks but no further repetition.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackListEntry {
    Names(Box<[GridIdent]>),
    Track(TrackSize),
    Repeat(RepeatCount, Box<[TrackListEntry]>),
}

/// One item of a subgrid `<line-name-list>`.
#[derive(Clone, Debug, PartialEq)]
pub enum LineNameListEntry {
    Names(Box<[GridIdent]>),
    Repeat(RepeatCount, Box<[Box<[GridIdent]>]>),
}

/// `grid-template-rows` / `grid-template-columns`.
#[derive(Clone, Debug, PartialEq)]
pub enum GridTemplate {
    None,
    Tracks(Box<[TrackListEntry]>),
    Subgrid(Box<[LineNameListEntry]>),
}

/// `grid-auto-rows` / `grid-auto-columns`: `<track-size>+`.
#[derive(Clone, Debug, PartialEq)]
pub struct GridAutoTracks(pub Box<[TrackSize]>);

impl TrackBreadth {
    fn is_fixed(self) -> bool {
        matches!(self, Self::LengthPercentage(_))
    }

    fn is_flexible(self) -> bool {
        matches!(self, Self::Fr(_))
    }

    fn parse<'i>(input: &mut Parser<'i>) -> TokenResult<Self> {
        if let Ok(breadth) = input.try_parse(|input| match input.next()?.clone() {
            Token::Ident(name) if name.eq_ignore_ascii_case("auto") => Ok(Self::Auto),
            Token::Ident(name) if name.eq_ignore_ascii_case("min-content") => Ok(Self::MinContent),
            Token::Ident(name) if name.eq_ignore_ascii_case("max-content") => Ok(Self::MaxContent),
            Token::Dimension { value, unit, .. }
                if unit.eq_ignore_ascii_case("fr") && value >= 0.0 && value.is_finite() =>
            {
                Ok(Self::Fr(value))
            },
            _ => invalid(),
        }) {
            return Ok(breadth);
        }
        let value = length_percentage(input)?;
        if is_negative(value) {
            return invalid();
        }
        Ok(Self::LengthPercentage(value))
    }
}

impl TrackBreadth {
    fn resolve_font_relative(self, em: f32, rem: f32) -> Self {
        match self {
            Self::LengthPercentage(value) => {
                Self::LengthPercentage(non_negative(value.resolve_font_relative(em, rem)))
            },
            breadth => breadth,
        }
    }

    fn resolve_relative(self, environment: crate::values::RelativeLengthEnvironment) -> Self {
        match self {
            Self::LengthPercentage(value) => {
                Self::LengthPercentage(non_negative(value.resolve_relative(environment)))
            },
            breadth => breadth,
        }
    }
}

/// Track breadths are non-negative: a math value that resolves to a negative
/// length clamps to zero (css-values-4 range checking).
fn non_negative(value: LengthPercentage) -> LengthPercentage {
    match value {
        LengthPercentage::Length(length) if length.value < 0.0 && !length.unit.is_relative() => {
            LengthPercentage::Length(crate::values::Length::px(0.0))
        },
        value => value,
    }
}

impl TrackSize {
    /// Resolve `em` and `rem` at computed-value time.
    pub fn resolve_font_relative(self, em: f32, rem: f32) -> Self {
        match self {
            Self::Breadth(breadth) => Self::Breadth(breadth.resolve_font_relative(em, rem)),
            Self::MinMax(min, max) => Self::MinMax(
                min.resolve_font_relative(em, rem),
                max.resolve_font_relative(em, rem),
            ),
            Self::FitContent(limit) => {
                Self::FitContent(non_negative(limit.resolve_font_relative(em, rem)))
            },
        }
    }

    /// Resolve viewport and container-relative lengths at computed-value time.
    pub fn resolve_relative(self, environment: crate::values::RelativeLengthEnvironment) -> Self {
        match self {
            Self::Breadth(breadth) => Self::Breadth(breadth.resolve_relative(environment)),
            Self::MinMax(min, max) => Self::MinMax(
                min.resolve_relative(environment),
                max.resolve_relative(environment),
            ),
            Self::FitContent(limit) => {
                Self::FitContent(non_negative(limit.resolve_relative(environment)))
            },
        }
    }

    /// `<fixed-size>`: usable inside `repeat(auto-fill | auto-fit, ...)`.
    pub fn is_fixed(self) -> bool {
        match self {
            Self::Breadth(breadth) => breadth.is_fixed(),
            Self::MinMax(min, max) => min.is_fixed() || (!min.is_flexible() && max.is_fixed()),
            Self::FitContent(_) => false,
        }
    }

    pub(crate) fn parse_tokens<'i>(input: &mut Parser<'i>) -> TokenResult<Self> {
        if let Ok(name) = input.try_parse(|input| {
            let name = input.expect_function()?.clone();
            if name.eq_ignore_ascii_case("minmax") || name.eq_ignore_ascii_case("fit-content") {
                Ok(name)
            } else {
                invalid()
            }
        }) {
            return input.parse_nested_block(|input| {
                if name.eq_ignore_ascii_case("minmax") {
                    let min = TrackBreadth::parse(input)?;
                    if min.is_flexible() {
                        return invalid();
                    }
                    input.expect_comma()?;
                    Ok(Self::MinMax(min, TrackBreadth::parse(input)?))
                } else if name.eq_ignore_ascii_case("fit-content") {
                    let limit = length_percentage(input)?;
                    if is_negative(limit) {
                        return invalid();
                    }
                    Ok(Self::FitContent(limit))
                } else {
                    invalid()
                }
            });
        }
        TrackBreadth::parse(input).map(Self::Breadth)
    }
}

/// `<line-names>`: a bracketed, possibly empty list of custom idents.
pub(super) fn parse_line_names<'i>(input: &mut Parser<'i>) -> TokenResult<Box<[GridIdent]>> {
    input.expect_square_bracket_block()?;
    input.parse_nested_block(|input| {
        let mut names = Vec::new();
        while !input.is_exhausted() {
            let name = input.expect_ident()?.clone();
            names.push(custom_ident(&name, &["span", "auto"]).map_or_else(invalid, Ok)?);
        }
        Ok(names.into_boxed_slice())
    })
}

fn parse_repeat_count<'i>(input: &mut Parser<'i>) -> TokenResult<RepeatCount> {
    if let Ok(count) = input.try_parse(|input| super::line::parse_integer_from(input, 1)) {
        return Ok(RepeatCount::Count(count as u32));
    }
    match input.next()?.clone() {
        Token::Ident(name) if name.eq_ignore_ascii_case("auto-fill") => Ok(RepeatCount::AutoFill),
        Token::Ident(name) if name.eq_ignore_ascii_case("auto-fit") => Ok(RepeatCount::AutoFit),
        _ => invalid(),
    }
}

/// Names and tracks, alternating with at most one name list between tracks.
/// `repeat` admits a repetition item; inside one it is `None`.
fn parse_entries<'i>(input: &mut Parser<'i>, repeat: bool) -> TokenResult<Vec<TrackListEntry>> {
    let mut entries: Vec<TrackListEntry> = Vec::new();
    while !input.is_exhausted() {
        if let Ok(names) = input.try_parse(parse_line_names) {
            if matches!(entries.last(), Some(TrackListEntry::Names(_))) {
                return invalid();
            }
            entries.push(TrackListEntry::Names(names));
            continue;
        }
        if repeat
            && let Ok(entry) = input.try_parse(|input| {
                input.expect_function_matching("repeat")?;
                input.parse_nested_block(|input| {
                    let count = parse_repeat_count(input)?;
                    input.expect_comma()?;
                    let body = parse_entries(input, false)?;
                    if !body
                        .iter()
                        .any(|entry| matches!(entry, TrackListEntry::Track(_)))
                    {
                        return invalid();
                    }
                    Ok(TrackListEntry::Repeat(count, body.into_boxed_slice()))
                })
            })
        {
            entries.push(entry);
            continue;
        }
        entries.push(TrackListEntry::Track(TrackSize::parse_tokens(input)?));
    }
    Ok(entries)
}

/// Check the `<auto-track-list>` restrictions: one auto repetition at most,
/// and with one, every track fixed.
fn valid_track_list(entries: &[TrackListEntry]) -> bool {
    let has_track = entries
        .iter()
        .any(|entry| !matches!(entry, TrackListEntry::Names(_)));
    let auto_repeats = entries
        .iter()
        .filter(|entry| {
            matches!(
                entry,
                TrackListEntry::Repeat(RepeatCount::AutoFill | RepeatCount::AutoFit, _)
            )
        })
        .count();
    let all_fixed = || {
        entries.iter().all(|entry| match entry {
            TrackListEntry::Names(_) => true,
            TrackListEntry::Track(track) => track.is_fixed(),
            TrackListEntry::Repeat(_, body) => body.iter().all(|entry| match entry {
                TrackListEntry::Track(track) => track.is_fixed(),
                _ => true,
            }),
        })
    };
    has_track && (auto_repeats == 0 || (auto_repeats == 1 && all_fixed()))
}

fn parse_line_name_list<'i>(input: &mut Parser<'i>) -> TokenResult<Vec<LineNameListEntry>> {
    let mut entries = Vec::new();
    let mut auto_fill = false;
    while !input.is_exhausted() {
        if let Ok(names) = input.try_parse(parse_line_names) {
            entries.push(LineNameListEntry::Names(names));
            continue;
        }
        input.expect_function_matching("repeat")?;
        let entry = input.parse_nested_block(|input| {
            let count = parse_repeat_count(input)?;
            if count == RepeatCount::AutoFit {
                return invalid();
            }
            input.expect_comma()?;
            let mut lists = Vec::new();
            while !input.is_exhausted() {
                lists.push(parse_line_names(input)?);
            }
            if lists.is_empty() {
                return invalid();
            }
            Ok(LineNameListEntry::Repeat(count, lists.into_boxed_slice()))
        })?;
        if matches!(entry, LineNameListEntry::Repeat(RepeatCount::AutoFill, _)) {
            if auto_fill {
                return invalid();
            }
            auto_fill = true;
        }
        entries.push(entry);
    }
    Ok(entries)
}

impl GridTemplate {
    /// Parse `none | <track-list> | <auto-track-list> | subgrid <line-name-list>?`.
    pub(crate) fn parse_tokens<'i>(input: &mut Parser<'i>) -> TokenResult<Self> {
        if input
            .try_parse(|input| input.expect_ident_matching("none"))
            .is_ok()
        {
            return Ok(Self::None);
        }
        if input
            .try_parse(|input| input.expect_ident_matching("subgrid"))
            .is_ok()
        {
            return parse_line_name_list(input).map(|list| Self::Subgrid(list.into_boxed_slice()));
        }
        let entries = parse_entries(input, true)?;
        if !valid_track_list(&entries) {
            return invalid();
        }
        Ok(Self::Tracks(entries.into_boxed_slice()))
    }

    /// Resolve `em` and `rem` in every track at computed-value time.
    pub fn resolve_font_relative(&self, em: f32, rem: f32) -> Self {
        self.map_tracks(|track| track.resolve_font_relative(em, rem))
    }

    /// Apply `map` to every track size, those inside a repetition included.
    pub fn map_tracks(&self, map: impl Fn(TrackSize) -> TrackSize) -> Self {
        fn entries(
            list: &[TrackListEntry],
            map: &impl Fn(TrackSize) -> TrackSize,
        ) -> Box<[TrackListEntry]> {
            list.iter()
                .map(|entry| match entry {
                    TrackListEntry::Track(track) => TrackListEntry::Track(map(*track)),
                    TrackListEntry::Repeat(count, body) => {
                        TrackListEntry::Repeat(*count, entries(body, map))
                    },
                    names => names.clone(),
                })
                .collect()
        }
        match self {
            Self::Tracks(list) => Self::Tracks(entries(list, &map)),
            other => other.clone(),
        }
    }

    /// The template's explicit track count when it has no auto repetition.
    pub fn explicit_track_count(&self) -> Option<u32> {
        let Self::Tracks(entries) = self else {
            return Some(0);
        };
        entries.iter().try_fold(0u32, |sum, entry| match entry {
            TrackListEntry::Names(_) => Some(sum),
            TrackListEntry::Track(_) => Some(sum + 1),
            TrackListEntry::Repeat(RepeatCount::Count(count), body) => {
                let tracks = body
                    .iter()
                    .filter(|entry| matches!(entry, TrackListEntry::Track(_)))
                    .count() as u32;
                Some(sum.saturating_add(count.saturating_mul(tracks)))
            },
            TrackListEntry::Repeat(..) => None,
        })
    }
}

impl FromStr for GridTemplate {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_whole(input, "a grid track list", Self::parse_tokens)
    }
}

impl FromStr for TrackSize {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_whole(input, "a grid track size", Self::parse_tokens)
    }
}

impl GridAutoTracks {
    /// Resolve `em` and `rem` at computed-value time.
    pub fn resolve_font_relative(&self, em: f32, rem: f32) -> Self {
        Self(
            self.0
                .iter()
                .map(|track| track.resolve_font_relative(em, rem))
                .collect(),
        )
    }

    /// The initial value, a single `auto` track.
    pub fn auto() -> Self {
        Self(Box::new([TrackSize::Breadth(TrackBreadth::Auto)]))
    }

    pub(crate) fn parse_tokens<'i>(input: &mut Parser<'i>) -> TokenResult<Self> {
        let mut tracks = vec![TrackSize::parse_tokens(input)?];
        while !input.is_exhausted() {
            tracks.push(TrackSize::parse_tokens(input)?);
        }
        Ok(Self(tracks.into_boxed_slice()))
    }
}

impl FromStr for GridAutoTracks {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_whole(input, "one or more grid track sizes", Self::parse_tokens)
    }
}

/// A unitless zero serializes as `0px` (CSSOM's canonical length).
fn write_length(formatter: &mut fmt::Formatter<'_>, value: LengthPercentage) -> fmt::Result {
    match value {
        LengthPercentage::Zero => formatter.write_str("0px"),
        LengthPercentage::Length(length) if length.value == 0.0 => {
            write!(formatter, "0{}", length.unit.suffix())
        },
        value => fmt::Display::fmt(&value, formatter),
    }
}

impl fmt::Display for TrackBreadth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::MinContent => formatter.write_str("min-content"),
            Self::MaxContent => formatter.write_str("max-content"),
            Self::Fr(value) => write!(formatter, "{}fr", format_number(*value)),
            Self::LengthPercentage(value) => write_length(formatter, *value),
        }
    }
}

impl fmt::Display for TrackSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Breadth(breadth) => breadth.fmt(formatter),
            Self::MinMax(min, max) => write!(formatter, "minmax({min}, {max})"),
            Self::FitContent(limit) => {
                formatter.write_str("fit-content(")?;
                write_length(formatter, *limit)?;
                formatter.write_str(")")
            },
        }
    }
}

impl fmt::Display for RepeatCount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Count(count) => count.fmt(formatter),
            Self::AutoFill => formatter.write_str("auto-fill"),
            Self::AutoFit => formatter.write_str("auto-fit"),
        }
    }
}

/// Write `[a b]`, empty lists included.
pub(super) fn write_names(formatter: &mut fmt::Formatter<'_>, names: &[GridIdent]) -> fmt::Result {
    formatter.write_str("[")?;
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            formatter.write_str(" ")?;
        }
        write_ident(formatter, name)?;
    }
    formatter.write_str("]")
}

/// Write entries separated by spaces, dropping empty name lists.
fn write_entries(formatter: &mut fmt::Formatter<'_>, entries: &[TrackListEntry]) -> fmt::Result {
    let mut first = true;
    for entry in entries {
        if matches!(entry, TrackListEntry::Names(names) if names.is_empty()) {
            continue;
        }
        if !first {
            formatter.write_str(" ")?;
        }
        first = false;
        fmt::Display::fmt(entry, formatter)?;
    }
    Ok(())
}

impl fmt::Display for TrackListEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Names(names) => write_names(formatter, names),
            Self::Track(track) => track.fmt(formatter),
            Self::Repeat(count, body) => {
                write!(formatter, "repeat({count}, ")?;
                write_entries(formatter, body)?;
                formatter.write_str(")")
            },
        }
    }
}

impl fmt::Display for GridTemplate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Tracks(entries) => write_entries(formatter, entries),
            Self::Subgrid(entries) => {
                formatter.write_str("subgrid")?;
                for entry in entries {
                    formatter.write_str(" ")?;
                    match entry {
                        LineNameListEntry::Names(names) => write_names(formatter, names)?,
                        LineNameListEntry::Repeat(count, lists) => {
                            write!(formatter, "repeat({count}, ")?;
                            for (index, names) in lists.iter().enumerate() {
                                if index > 0 {
                                    formatter.write_str(" ")?;
                                }
                                write_names(formatter, names)?;
                            }
                            formatter.write_str(")")?;
                        },
                    }
                }
                Ok(())
            },
        }
    }
}

impl fmt::Display for GridAutoTracks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, track) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(" ")?;
            }
            track.fmt(formatter)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "track_tests.rs"]
mod tests;
