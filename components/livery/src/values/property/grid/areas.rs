// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! `grid-template-areas` (css-grid-2 §7.3): a rectangle of cells, each named
//! or null, from which the named areas are derived at parse time.

use std::{fmt, ops::Range, str::FromStr};

use cssparser::Parser;

use super::{GridIdent, ParseError, TokenResult, invalid, parse_whole};

/// One named area: the rows and columns it covers, as zero-based track
/// ranges of the explicit grid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedArea {
    pub name: GridIdent,
    pub rows: Range<u32>,
    pub columns: Range<u32>,
}

/// A validated area grid: row-major cells and the areas they spell.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GridAreas {
    cells: Box<[Option<GridIdent>]>,
    columns: u32,
    areas: Box<[NamedArea]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GridTemplateAreas {
    None,
    Areas(GridAreas),
}

/// Split one row string into cell tokens; `None` on a trash token.
fn row_cells(row: &str) -> Option<Vec<Option<GridIdent>>> {
    let mut cells = Vec::new();
    let mut chars = row.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0C') {
            chars.next();
        } else if ch == '.' {
            while chars.next_if_eq(&'.').is_some() {}
            cells.push(None);
        } else if is_name_code_point(ch) {
            let mut name = String::new();
            while let Some(ch) = chars.next_if(|ch| is_name_code_point(*ch)) {
                name.push(ch);
            }
            cells.push(Some(name.into()));
        } else {
            return None;
        }
    }
    Some(cells)
}

fn is_name_code_point(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii()
}

impl GridAreas {
    /// Build from row strings; rows must be non-empty, equally long, and
    /// spell every name as one filled rectangle.
    pub fn from_rows<'a>(rows: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let mut cells = Vec::new();
        let mut columns = None;
        for row in rows {
            let row = row_cells(row)?;
            if row.is_empty() || columns.is_some_and(|columns| columns != row.len()) {
                return None;
            }
            columns = Some(row.len());
            cells.extend(row);
        }
        let columns = u32::try_from(columns?).ok()?;
        let mut areas: Vec<NamedArea> = Vec::new();
        let mut index_of: std::collections::HashMap<&str, usize> = Default::default();
        for (index, cell) in cells.iter().enumerate() {
            let Some(name) = cell else { continue };
            let (row, column) = (index as u32 / columns, index as u32 % columns);
            match index_of.get(&**name) {
                Some(&at) => {
                    let area = &mut areas[at];
                    area.rows.end = area.rows.end.max(row + 1);
                    area.columns.end = area.columns.end.max(column + 1);
                },
                None => {
                    index_of.insert(name, areas.len());
                    areas.push(NamedArea {
                        name: name.clone(),
                        rows: row..row + 1,
                        columns: column..column + 1,
                    });
                },
            }
        }
        let count = areas.iter().fold(0u64, |count, area| {
            count + (area.rows.len() * area.columns.len()) as u64
        });
        let rectangular = areas.iter().all(|area| {
            area.rows.clone().all(|row| {
                area.columns.clone().all(|column| {
                    cells[(row * columns + column) as usize].as_ref() == Some(&area.name)
                })
            })
        });
        let named = cells.iter().filter(|cell| cell.is_some()).count() as u64;
        (rectangular && count == named).then(|| Self {
            cells: cells.into_boxed_slice(),
            columns,
            areas: areas.into_boxed_slice(),
        })
    }

    pub fn row_count(&self) -> u32 {
        self.cells.len() as u32 / self.columns
    }

    pub fn column_count(&self) -> u32 {
        self.columns
    }

    pub fn areas(&self) -> &[NamedArea] {
        &self.areas
    }

    /// The serialized string for one row, quotes included.
    pub fn row_string(&self, row: u32) -> String {
        let start = (row * self.columns) as usize;
        let mut text = String::new();
        for (index, cell) in self.cells[start..start + self.columns as usize]
            .iter()
            .enumerate()
        {
            if index > 0 {
                text.push(' ');
            }
            text.push_str(cell.as_deref().unwrap_or("."));
        }
        let mut quoted = String::new();
        let _ = cssparser::serialize_string(&text, &mut quoted);
        quoted
    }
}

/// Parse `<string>+` into its unquoted rows.
pub(super) fn parse_strings<'i>(input: &mut Parser<'i>) -> TokenResult<Vec<String>> {
    let mut rows = vec![input.expect_string()?.to_string()];
    while let Ok(row) = input.try_parse(|input| input.expect_string().map(|row| row.to_string())) {
        rows.push(row);
    }
    Ok(rows)
}

impl GridTemplateAreas {
    pub(crate) fn parse_tokens<'i>(input: &mut Parser<'i>) -> TokenResult<Self> {
        if input
            .try_parse(|input| input.expect_ident_matching("none"))
            .is_ok()
        {
            return Ok(Self::None);
        }
        let rows = parse_strings(input)?;
        GridAreas::from_rows(rows.iter().map(String::as_str))
            .map(Self::Areas)
            .map_or_else(invalid, Ok)
    }
}

impl FromStr for GridTemplateAreas {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_whole(input, "none or grid area strings", Self::parse_tokens)
    }
}

impl fmt::Display for GridTemplateAreas {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Areas(areas) = self else {
            return formatter.write_str("none");
        };
        for row in 0..areas.row_count() {
            if row > 0 {
                formatter.write_str(" ")?;
            }
            formatter.write_str(&areas.row_string(row))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_strings_normalize_and_derive_areas() {
        let value: GridTemplateAreas = "\"  a  \t  b  \" \"a ...\"".parse().unwrap();
        assert_eq!(value.to_string(), "\"a b\" \"a .\"");
        let GridTemplateAreas::Areas(areas) = value else {
            panic!()
        };
        assert_eq!(areas.areas()[0].rows, 0..2);
        assert_eq!(areas.areas()[1].columns, 1..2);
        assert_eq!(
            "\"1st 2nd 3rd\""
                .parse::<GridTemplateAreas>()
                .unwrap()
                .to_string(),
            "\"1st 2nd 3rd\""
        );
    }

    #[test]
    fn invalid_area_grids_reject() {
        for input in [
            "auto",
            "none \"a\"",
            "\"a\" none",
            "\"\"",
            "\" \"",
            "\".\" \"\"",
            "\"a b\" \"a\"",
            "\"a b a\"",
            "\"a .\" \". a\"",
            "\"a!\"",
        ] {
            assert!(input.parse::<GridTemplateAreas>().is_err(), "{input}");
        }
    }
}
