use std::collections::HashSet;

use document_session_api::{DocumentA11yRole, DocumentA11ySort, DocumentA11yTable};
use layout_dom_api::LayoutDom;

use super::attributes::{Attributes, attr, html_tag};

const MAX_COLSPAN: u32 = 1000;
const MAX_ROWSPAN: u32 = 65534;

fn row_table<D: LayoutDom>(dom: &D, row: D::NodeId) -> Option<D::NodeId> {
    let parent = dom.parent(row)?;
    match html_tag(dom, parent)? {
        "table" => Some(parent),
        "thead" | "tbody" | "tfoot" => dom
            .parent(parent)
            .filter(|table| html_tag(dom, *table) == Some("table")),
        _ => None,
    }
}

pub(super) fn html_non_negative(value: &str) -> Option<u64> {
    let rest = value.trim_start_matches(['\t', '\n', '\x0C', '\r', ' ']);
    let (negative, rest) = match rest.as_bytes().first() {
        Some(b'-') => (true, &rest[1..]),
        Some(b'+') => (false, &rest[1..]),
        _ => (false, rest),
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit);
    let mut seen = false;
    let mut out = 0u64;
    for digit in digits {
        seen = true;
        out = out
            .saturating_mul(10)
            .saturating_add(u64::from(digit - b'0'));
    }
    (seen && (!negative || out == 0)).then_some(out)
}

fn native_span(value: Option<&str>, max: u32) -> u32 {
    value
        .and_then(html_non_negative)
        .map_or(1, |span| span.clamp(1, u64::from(max)) as u32)
}

const SORTS: &[(&str, DocumentA11ySort)] = &[
    ("none", DocumentA11ySort::None),
    ("ascending", DocumentA11ySort::Ascending),
    ("descending", DocumentA11ySort::Descending),
    ("other", DocumentA11ySort::Other),
];

/// `native` for a cell of an HTML table, whose spans are HTML's own.
pub(super) fn table_properties(attrs: &Attributes<'_>, native: bool) -> DocumentA11yTable {
    let span = |native_name, max, aria_name| {
        if native {
            attrs
                .get(native_name)
                .map(|value| native_span(Some(value), max))
        } else {
            attrs.span(aria_name)
        }
    };
    DocumentA11yTable {
        row_count: attrs.count("aria-rowcount"),
        column_count: attrs.count("aria-colcount"),
        row_index: attrs.index("aria-rowindex"),
        column_index: attrs.index("aria-colindex"),
        row_span: span("rowspan", MAX_ROWSPAN, "aria-rowspan"),
        column_span: span("colspan", MAX_COLSPAN, "aria-colspan"),
        sort: attrs.one_of("aria-sort", SORTS),
    }
}

struct Slotted<Id> {
    node: Id,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    data: bool,
}

fn form_table<D: LayoutDom>(dom: &D, table: D::NodeId) -> Vec<Slotted<D::NodeId>> {
    let mut cells = Vec::new();
    let mut taken = HashSet::new();
    let (mut y, mut height) = (0usize, 0usize);
    let mut row = |row: D::NodeId, y: &mut usize, height: &mut usize| {
        if *height == *y {
            *height += 1;
        }
        let mut x = 0;
        for cell in dom.dom_children(row) {
            let data = match html_tag(dom, cell) {
                Some("td") => true,
                Some("th") => false,
                _ => continue,
            };
            while taken.contains(&(x, *y)) {
                x += 1;
            }
            let width = native_span(attr(dom, cell, "colspan"), MAX_COLSPAN) as usize;
            let tall = native_span(attr(dom, cell, "rowspan"), MAX_ROWSPAN) as usize;
            *height = (*height).max(*y + tall);
            for slot_x in x..x + width {
                for slot_y in *y..*y + tall {
                    taken.insert((slot_x, slot_y));
                }
            }
            cells.push(Slotted {
                node: cell,
                x,
                y: *y,
                width,
                height: tall,
                data,
            });
            x += width;
        }
        *y += 1;
    };
    for child in dom.dom_children(table) {
        match html_tag(dom, child) {
            Some("tr") => row(child, &mut y, &mut height),
            Some("thead" | "tbody" | "tfoot") => {
                y = height;
                for member in dom.dom_children(child) {
                    if html_tag(dom, member) == Some("tr") {
                        row(member, &mut y, &mut height);
                    }
                }
                y = height;
            },
            _ => {},
        }
    }
    cells
}

fn header_axis<D: LayoutDom>(dom: &D, table: D::NodeId, th: D::NodeId) -> Option<bool> {
    let scope = attr(dom, th, "scope").unwrap_or("");
    for (keyword, column) in [
        ("col", true),
        ("colgroup", true),
        ("row", false),
        ("rowgroup", false),
    ] {
        if scope.eq_ignore_ascii_case(keyword) {
            return Some(column);
        }
    }
    let cells = form_table(dom, table);
    let cell = cells.iter().find(|cell| cell.node == th)?;
    let overlaps = |a: usize, a_len: usize, b: usize, b_len: usize| a < b + b_len && b < a + a_len;
    let data_in_rows = cells
        .iter()
        .any(|d| d.data && overlaps(d.y, d.height, cell.y, cell.height));
    if !data_in_rows {
        return Some(true);
    }
    let data_in_columns = cells
        .iter()
        .any(|d| d.data && overlaps(d.x, d.width, cell.x, cell.width));
    (!data_in_columns).then_some(false)
}

/// Whether a table still is one for assistive technology, so that its parts mean something.
fn is_tabular<D: LayoutDom>(dom: &D, table: D::NodeId) -> bool {
    matches!(
        super::document_role(dom, table),
        DocumentA11yRole::Table | DocumentA11yRole::Grid | DocumentA11yRole::TreeGrid
    )
}

pub(super) fn native_section_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> DocumentA11yRole {
    let mut table = dom.parent(node).into_iter();
    match table.any(|table| html_tag(dom, table) == Some("table") && is_tabular(dom, table)) {
        true => DocumentA11yRole::RowGroup,
        false => DocumentA11yRole::Unknown,
    }
}

pub(super) fn native_row_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> DocumentA11yRole {
    match row_table(dom, node).is_none_or(|table| is_tabular(dom, table)) {
        true => DocumentA11yRole::Row,
        false => DocumentA11yRole::Unknown,
    }
}

pub(super) fn native_cell_role<D: LayoutDom>(dom: &D, node: D::NodeId) -> DocumentA11yRole {
    let Some(table) = dom
        .parent(node)
        .filter(|row| html_tag(dom, *row) == Some("tr"))
        .and_then(|row| row_table(dom, row))
    else {
        return DocumentA11yRole::Cell;
    };
    if !is_tabular(dom, table) {
        return DocumentA11yRole::Unknown;
    }
    if html_tag(dom, node) == Some("th") {
        match header_axis(dom, table, node) {
            Some(true) => return DocumentA11yRole::ColumnHeader,
            Some(false) => return DocumentA11yRole::RowHeader,
            None => {},
        }
    }
    match super::document_role(dom, table) {
        DocumentA11yRole::Grid | DocumentA11yRole::TreeGrid => DocumentA11yRole::GridCell,
        _ => DocumentA11yRole::Cell,
    }
}
