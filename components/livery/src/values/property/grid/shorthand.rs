// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The grid shorthands (css-grid-2 §7.4, §7.8, §8.4): parsing into
//! longhand values and the shortest serialization back, or none when the
//! longhands have no shorthand spelling.

use cssparser::{Parser, Token};

use super::{
    GridAreas, GridAutoTracks, GridLine, GridTemplate, GridTemplateAreas, TokenResult,
    TrackBreadth, TrackListEntry, TrackSize, invalid, parse_whole,
};
use crate::values::GridAutoFlow;

/// Split at top-level `/` delimiters, outside blocks and strings.
pub(super) fn split_slashes(input: &str) -> Vec<&str> {
    let mut parser = Parser::new(input);
    let mut parts = Vec::new();
    let mut start = parser.position();
    loop {
        let before = parser.position();
        match parser.next_including_whitespace_and_comments() {
            Ok(Token::Delim('/')) => {
                parts.push(parser.slice(start..before));
                start = parser.position();
            },
            Ok(_) => {},
            Err(_) => break,
        }
    }
    parts.push(parser.slice_from(start));
    parts
}

/// Expand `grid-row`/`grid-column` (two lines) or `grid-area` (four),
/// copying a bare identifier into omitted opposite edges.
pub fn parse_placement(value: &str, count: usize) -> Option<Vec<GridLine>> {
    let parts = split_slashes(value);
    if parts.len() > count {
        return None;
    }
    let mut lines = parts
        .iter()
        .map(|part| part.parse::<GridLine>().ok())
        .collect::<Option<Vec<_>>>()?;
    while lines.len() < count {
        // Each omitted edge copies the edge two before it (§8.4).
        let source = lines.len().saturating_sub(count / 2);
        lines.push(omitted_copy(&lines[source]));
    }
    Some(lines)
}

fn omitted_copy(line: &GridLine) -> GridLine {
    match line {
        GridLine::Ident(name) => GridLine::Ident(name.clone()),
        _ => GridLine::Auto,
    }
}

/// The shortest placement shorthand for `lines` (two or four of them).
pub fn serialize_placement(lines: &[GridLine]) -> String {
    let half = lines.len() / 2;
    let mut kept = lines.len();
    while kept > 1 && lines[kept - 1] == omitted_copy(&lines[kept - 1 - half.min(kept - 1)]) {
        kept -= 1;
    }
    lines[..kept]
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" / ")
}

/// The three longhands `grid-template` sets.
#[derive(Clone, Debug, PartialEq)]
pub struct GridTemplateParts {
    pub rows: GridTemplate,
    pub columns: GridTemplate,
    pub areas: GridTemplateAreas,
}

/// The six longhands `grid` sets.
#[derive(Clone, Debug, PartialEq)]
pub struct GridParts {
    pub template: GridTemplateParts,
    pub auto_rows: GridAutoTracks,
    pub auto_columns: GridAutoTracks,
    pub auto_flow: GridAutoFlow,
}

const NONE: GridTemplateParts = GridTemplateParts {
    rows: GridTemplate::None,
    columns: GridTemplate::None,
    areas: GridTemplateAreas::None,
};

/// `[ <line-names>? <string> <track-size>? <line-names>? ]+`: the row axis
/// as a track list, names between rows merged, and the area strings.
fn parse_area_rows<'i>(input: &mut Parser<'i>) -> TokenResult<(Vec<TrackListEntry>, Vec<String>)> {
    let mut entries: Vec<TrackListEntry> = Vec::new();
    let mut rows = Vec::new();
    while rows.is_empty() || !input.is_exhausted() {
        if let Ok(names) = input.try_parse(super::track::parse_line_names) {
            match entries.last_mut() {
                Some(TrackListEntry::Names(previous)) => {
                    *previous = previous.iter().chain(names.iter()).cloned().collect();
                },
                _ => entries.push(TrackListEntry::Names(names)),
            }
        }
        rows.push(input.expect_string()?.to_string());
        let size = input
            .try_parse(TrackSize::parse_tokens)
            .unwrap_or(TrackSize::Breadth(TrackBreadth::Auto));
        entries.push(TrackListEntry::Track(size));
        if let Ok(names) = input.try_parse(super::track::parse_line_names) {
            entries.push(TrackListEntry::Names(names));
        }
    }
    Ok((entries, rows))
}

fn has_repeat(template: &GridTemplate) -> bool {
    match template {
        GridTemplate::Tracks(entries) => entries
            .iter()
            .any(|entry| matches!(entry, TrackListEntry::Repeat(..))),
        _ => false,
    }
}

impl GridTemplateParts {
    pub fn parse(value: &str) -> Option<Self> {
        if parse_whole(value, "none", |input| {
            input.expect_ident_matching("none").map_err(Into::into)
        })
        .is_ok()
        {
            return Some(NONE);
        }
        let parts = split_slashes(value);
        if let [rows, columns] = parts.as_slice()
            && let (Ok(rows), Ok(columns)) = (rows.parse(), columns.parse())
        {
            return Some(Self {
                rows,
                columns,
                areas: GridTemplateAreas::None,
            });
        }
        let (entries, strings) = parse_whole(parts[0], "grid areas", parse_area_rows).ok()?;
        let areas = GridAreas::from_rows(strings.iter().map(String::as_str))?;
        let columns = match parts.as_slice() {
            [_] => GridTemplate::None,
            [_, columns] => {
                let columns: GridTemplate = columns.parse().ok()?;
                if !matches!(columns, GridTemplate::Tracks(_)) || has_repeat(&columns) {
                    return None;
                }
                columns
            },
            _ => return None,
        };
        Some(Self {
            rows: GridTemplate::Tracks(entries.into_boxed_slice()),
            columns,
            areas: GridTemplateAreas::Areas(areas),
        })
    }

    /// The shortest `grid-template` value, or `None` when the rows cannot
    /// carry the area strings.
    pub fn serialize(&self) -> Option<String> {
        let GridTemplateAreas::Areas(areas) = &self.areas else {
            if self.rows == GridTemplate::None && self.columns == GridTemplate::None {
                return Some("none".to_owned());
            }
            return Some(format!("{} / {}", self.rows, self.columns));
        };
        let GridTemplate::Tracks(entries) = &self.rows else {
            return None;
        };
        if has_repeat(&self.rows) || self.rows.explicit_track_count() != Some(areas.row_count()) {
            return None;
        }
        let mut words = Vec::new();
        let mut row = 0;
        for entry in entries.iter() {
            match entry {
                TrackListEntry::Names(names) if names.is_empty() => {},
                TrackListEntry::Names(_) => words.push(entry.to_string()),
                TrackListEntry::Track(size) => {
                    words.push(areas.row_string(row));
                    row += 1;
                    if *size != TrackSize::Breadth(TrackBreadth::Auto) {
                        words.push(size.to_string());
                    }
                },
                TrackListEntry::Repeat(..) => return None,
            }
        }
        match &self.columns {
            GridTemplate::None => {},
            columns @ GridTemplate::Tracks(_) if !has_repeat(columns) => {
                words.push(format!("/ {columns}"));
            },
            _ => return None,
        }
        Some(words.join(" "))
    }
}

/// `[ auto-flow && dense? ] <auto-tracks>?`; returns `(dense, tracks)`.
fn parse_auto_flow<'i>(input: &mut Parser<'i>) -> TokenResult<(bool, GridAutoTracks)> {
    let (mut flow, mut dense) = (false, false);
    loop {
        if !flow
            && input
                .try_parse(|input| input.expect_ident_matching("auto-flow"))
                .is_ok()
        {
            flow = true;
        } else if !dense
            && input
                .try_parse(|input| input.expect_ident_matching("dense"))
                .is_ok()
        {
            dense = true;
        } else {
            break;
        }
    }
    if !flow {
        return invalid();
    }
    let tracks = if input.is_exhausted() {
        GridAutoTracks::auto()
    } else {
        GridAutoTracks::parse_tokens(input)?
    };
    Ok((dense, tracks))
}

impl GridParts {
    pub fn parse(value: &str) -> Option<Self> {
        if let Some(template) = GridTemplateParts::parse(value) {
            return Some(Self {
                template,
                auto_rows: GridAutoTracks::auto(),
                auto_columns: GridAutoTracks::auto(),
                auto_flow: GridAutoFlow::Row,
            });
        }
        let parts = split_slashes(value);
        let [rows, columns] = parts.as_slice() else {
            return None;
        };
        if let Ok((dense, auto_rows)) = parse_whole(rows, "auto-flow", parse_auto_flow) {
            return Some(Self {
                template: GridTemplateParts {
                    columns: columns.parse().ok()?,
                    ..NONE
                },
                auto_rows,
                auto_columns: GridAutoTracks::auto(),
                auto_flow: if dense {
                    GridAutoFlow::RowDense
                } else {
                    GridAutoFlow::Row
                },
            });
        }
        let (dense, auto_columns) = parse_whole(columns, "auto-flow", parse_auto_flow).ok()?;
        Some(Self {
            template: GridTemplateParts {
                rows: rows.parse().ok()?,
                ..NONE
            },
            auto_rows: GridAutoTracks::auto(),
            auto_columns,
            auto_flow: if dense {
                GridAutoFlow::ColumnDense
            } else {
                GridAutoFlow::Column
            },
        })
    }

    /// The shortest `grid` value, or `None` when the longhands mix the
    /// template and auto-flow forms.
    pub fn serialize(&self) -> Option<String> {
        let auto = GridAutoTracks::auto();
        let (rows_auto, columns_auto) = (self.auto_rows == auto, self.auto_columns == auto);
        if rows_auto && columns_auto && self.auto_flow == GridAutoFlow::Row {
            return self.template.serialize();
        }
        if self.template.areas != GridTemplateAreas::None {
            return None;
        }
        let flow = |dense: bool, tracks: &GridAutoTracks, is_auto: bool| {
            let mut text = "auto-flow".to_owned();
            if dense {
                text.push_str(" dense");
            }
            if !is_auto {
                text.push_str(&format!(" {tracks}"));
            }
            text
        };
        match self.auto_flow {
            GridAutoFlow::Row | GridAutoFlow::RowDense
                if self.template.rows == GridTemplate::None && columns_auto =>
            {
                let dense = self.auto_flow == GridAutoFlow::RowDense;
                Some(format!(
                    "{} / {}",
                    flow(dense, &self.auto_rows, rows_auto),
                    self.template.columns
                ))
            },
            GridAutoFlow::Column | GridAutoFlow::ColumnDense
                if self.template.columns == GridTemplate::None && rows_auto =>
            {
                let dense = self.auto_flow == GridAutoFlow::ColumnDense;
                Some(format!(
                    "{} / {}",
                    self.template.rows,
                    flow(dense, &self.auto_columns, columns_auto)
                ))
            },
            _ => None,
        }
    }
}

/// The grid shorthands' computed serialization: the shortest form of the
/// computed longhands, empty when they have no shorthand spelling.
pub fn computed_grid_shorthand(
    values: &crate::ComputedValues,
    shorthand: crate::ShorthandId,
) -> Option<String> {
    use crate::ShorthandId;
    let template = || GridTemplateParts {
        rows: values.grid_template_rows.clone(),
        columns: values.grid_template_columns.clone(),
        areas: values.grid_template_areas.clone(),
    };
    Some(match shorthand {
        ShorthandId::GridRow => {
            serialize_placement(&[values.grid_row_start.clone(), values.grid_row_end.clone()])
        },
        ShorthandId::GridColumn => serialize_placement(&[
            values.grid_column_start.clone(),
            values.grid_column_end.clone(),
        ]),
        ShorthandId::GridArea => serialize_placement(&[
            values.grid_row_start.clone(),
            values.grid_column_start.clone(),
            values.grid_row_end.clone(),
            values.grid_column_end.clone(),
        ]),
        ShorthandId::GridTemplate => template().serialize().unwrap_or_default(),
        ShorthandId::Grid => GridParts {
            template: template(),
            auto_rows: values.grid_auto_rows.clone(),
            auto_columns: values.grid_auto_columns.clone(),
            auto_flow: values.grid_auto_flow,
        }
        .serialize()
        .unwrap_or_default(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_shorthands_copy_and_drop_identifiers() {
        for (count, input, expected) in [
            (2, "i / i", "i"),
            (2, "2 i / auto", "2 i"),
            (2, "i / auto", "i / auto"),
            (2, "auto/auto", "auto"),
            (4, "auto / i / auto / i", "auto / i"),
            (4, "1 / auto / i / auto", "1 / auto / i"),
            (4, "i / i / auto / auto", "i / i / auto / auto"),
            (4, "--a", "--a"),
        ] {
            let lines = parse_placement(input, count).expect(input);
            assert_eq!(serialize_placement(&lines), expected, "{input}");
        }
        assert!(parse_placement("1 / 2 / 3", 2).is_none());
        assert!(parse_placement("auto / initial", 4).is_none());
    }

    #[test]
    fn grid_template_round_trips() {
        for (input, expected) in [
            ("none / none", "none"),
            ("[] 10px [] / [] auto []", "10px / auto"),
            ("[a] \"a\" 10px []", "[a] \"a\" 10px"),
            ("\"a\" auto", "\"a\""),
            ("\"a\" [a] [b] \"b\"", "\"a\" [a b] \"b\""),
            ("\"a\" / 0", "\"a\" / 0px"),
            (
                "\"a\" auto [a] \"b\" auto [b] / 10px",
                "\"a\" [a] \"b\" [b] / 10px",
            ),
        ] {
            let parts = GridTemplateParts::parse(input).expect(input);
            assert_eq!(parts.serialize().as_deref(), Some(expected), "{input}");
        }
        for invalid in [
            "auto",
            "10px",
            "[a] 10px",
            "\"a\" [a] [a]",
            "\"a\" / none",
            "none / \"a\"",
            "\"a\" 10px 10px",
        ] {
            assert!(GridTemplateParts::parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn grid_round_trips_both_forms() {
        for (input, expected) in [
            (
                "100px / dense auto-flow 100px",
                "100px / auto-flow dense 100px",
            ),
            ("auto-flow auto / 100px 100px", "none / 100px 100px"),
            ("auto-flow 1fr / none", "auto-flow 1fr / none"),
            ("1px / auto-flow", "1px / auto-flow"),
        ] {
            let parts = GridParts::parse(input).expect(input);
            assert_eq!(parts.serialize().as_deref(), Some(expected), "{input}");
        }
        for invalid in [
            "auto-flow 100px",
            "auto-flow / auto-flow",
            "\"a\" / none",
            "auto / auto-flow foo()",
        ] {
            assert!(GridParts::parse(invalid).is_none(), "{invalid}");
        }
    }
}
