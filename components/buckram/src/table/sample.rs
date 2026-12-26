use std::collections::HashMap;

use super::*;
use crate::{
    Baselines, BlockBoxSizing, BlockSizeValue, BoxGeneration, BoxOrigin, BoxTreeInput,
    DisplayInside, DisplayOutside, DisplayRole, FlowAxes, FlowLength, IntrinsicSizes, LinePair,
    PerAxis, PositioningScheme, generate_box_tree,
};

const TABLE: u32 = 0;
const ONE_LETTER: IntrinsicSizes = IntrinsicSizes {
    min_content: 10.0,
    max_content: 10.0,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Axis {
    Inline,
    Block,
}

#[derive(Clone, Debug)]
struct Part {
    id: u32,
    role: Option<InternalTableRole>,
    style: TableAxisStyle,
    input: TableCellInput,
    contents: Option<LinePair<f32>>,
    baseline: Option<f32>,
    alignment: TableCellAlignment,
    follows_height: bool,
    hidden: bool,
    fixed: bool,
    spacing: f32,
    children: Vec<Part>,
}

impl Part {
    fn read(id: u32, source: &str) -> Self {
        let mut words = source.split_whitespace();
        let mut part = Self {
            id,
            role: match words.next().expect("a part starts with its kind") {
                "table" => None,
                "head" => Some(InternalTableRole::HeaderGroup),
                "body" => Some(InternalTableRole::RowGroup),
                "foot" => Some(InternalTableRole::FooterGroup),
                "row" => Some(InternalTableRole::Row),
                "group" => Some(InternalTableRole::ColumnGroup),
                "col" => Some(InternalTableRole::Column),
                "cell" => Some(InternalTableRole::Cell),
                other => panic!("unknown part {other}"),
            },
            style: TableAxisStyle::default(),
            input: TableCellInput::default(),
            contents: None,
            baseline: None,
            alignment: TableCellAlignment::Top,
            follows_height: false,
            hidden: false,
            fixed: false,
            spacing: 0.0,
            children: Vec::new(),
        };
        while let Some(word) = words.next() {
            let mut next = || {
                words
                    .next()
                    .unwrap_or_else(|| panic!("{word} needs a value"))
            };
            let number = |text: &str| text.parse::<f32>().expect("a number");
            match word {
                "min" => part.style.minimum = size(next()),
                "max" => part.style.maximum = size(next()),
                "pad" => {
                    let side = length(next());
                    part.style.padding = LinePair::new(side, side);
                },
                "edge" => {
                    let side = number(next());
                    part.style.border = LinePair::new(side, side);
                },
                "border-box" => part.style.box_sizing = BlockBoxSizing::BorderBox,
                "has" => {
                    let least = number(next());
                    part.contents = Some(LinePair::new(least, least));
                },
                "to" => {
                    let least = part.contents.expect("a least size comes first").start;
                    part.contents = Some(LinePair::new(least, number(next())));
                },
                "on" => {
                    part.baseline = Some(number(next()));
                    part.alignment = TableCellAlignment::Baseline;
                },
                "baseline" => part.alignment = TableCellAlignment::Baseline,
                "middle" => part.alignment = TableCellAlignment::Middle,
                "bottom" => part.alignment = TableCellAlignment::Bottom,
                "follows" => part.follows_height = true,
                "wide" => part.input.column_span = number(next()) as usize,
                "tall" => part.input.row_span = TableRowSpan::Count(number(next()) as usize),
                "keeps" => part.input.keeps_width = true,
                "hidden" => part.hidden = true,
                "fixed" => part.fixed = true,
                "spacing" => part.spacing = number(next()),
                _ => part.style.preferred = size(word),
            }
        }
        part
    }

    fn takes(&self, role: Option<InternalTableRole>) -> bool {
        use InternalTableRole as Role;
        matches!(
            (self.role, role),
            (
                Some(Role::HeaderGroup | Role::RowGroup | Role::FooterGroup),
                Some(Role::Row | Role::Cell)
            ) | (Some(Role::Row), Some(Role::Cell))
                | (Some(Role::ColumnGroup), Some(Role::Column))
        )
    }

    fn add(&mut self, part: Part) {
        match self.children.last_mut() {
            Some(last) if last.takes(part.role) => last.add(part),
            _ => self.children.push(part),
        }
    }

    fn visit(&self, seen: &mut impl FnMut(&Part)) {
        seen(self);
        for child in &self.children {
            child.visit(seen);
        }
    }

    fn input(&self) -> BoxTreeInput<u32> {
        BoxTreeInput::new(
            BoxOrigin::Element(self.id),
            DisplayRole {
                generation: BoxGeneration::Normal,
                outside: self.role.is_none().then_some(DisplayOutside::Block),
                inside: self.role.is_none().then_some(DisplayInside::Table),
                list_item: false,
                internal_table: self.role,
            },
            FlowAxes::HORIZONTAL_LTR,
            PositioningScheme::Static,
            false,
            self.children.iter().map(Part::input).collect(),
        )
    }
}

fn length(word: &str) -> FlowLength {
    let number = |text: &str| text.parse::<f32>().expect("a length");
    match word.strip_suffix('%') {
        Some(percentage) => FlowLength {
            percentage: number(percentage) / 100.0,
            ..FlowLength::default()
        },
        None => FlowLength {
            px: number(word),
            ..FlowLength::default()
        },
    }
}

fn size(word: &str) -> BlockSizeValue {
    match word {
        "min-content" => BlockSizeValue::MinContent,
        "max-content" => BlockSizeValue::MaxContent,
        _ => BlockSizeValue::Length(length(word)),
    }
}

pub(super) struct Sample {
    pub(super) grid: TableGrid,
    pub(super) styles: TableStyles,
    pub(super) contents: Vec<IntrinsicSizes>,
    pub(super) outputs: Vec<TableCellOutput>,
    pub(super) names: HashMap<BoxId, u32>,
}

impl Sample {
    pub(super) fn inline(source: &str) -> Self {
        Self::read(Axis::Inline, source)
    }

    pub(super) fn block(source: &str) -> Self {
        Self::read(Axis::Block, source)
    }

    fn read(axis: Axis, source: &str) -> Self {
        let mut parts = source
            .split('/')
            .zip(TABLE..)
            .map(|(part, id)| Part::read(id, part));
        let mut table = parts.next().expect("a table");
        for part in parts {
            table.add(part);
        }

        let tree = generate_box_tree([table.input()]);
        let mut inputs = TableGridInputs::default();
        let mut by_box = HashMap::new();
        let mut names = HashMap::new();
        table.visit(&mut |part| {
            let source = tree.principal_box(part.id).expect("every part has a box");
            names.insert(source, part.id);
            let track = TableTrackInput {
                span: part.input.column_span,
            };
            match part.role {
                Some(InternalTableRole::Cell) => inputs.set_cell(source, part.input),
                Some(InternalTableRole::Column) => inputs.set_column(source, track),
                Some(InternalTableRole::ColumnGroup) => inputs.set_column_group(source, track),
                _ => {},
            }
            by_box.insert(source, part.clone());
        });
        let grid_box = tree.principal_box(TABLE).expect("a table grid");
        let grid = TableGrid::from_box_tree(&tree, grid_box, &inputs);

        let style = |source: BoxId| {
            by_box
                .get(&source)
                .map(|part| part.style)
                .unwrap_or_default()
        };
        let is_hidden = |source: BoxId| by_box.get(&source).is_some_and(|part| part.hidden);
        let tracks = |tracks: &[TableTrack]| {
            tracks
                .iter()
                .map(|track| track.source.map(style).unwrap_or_default())
                .collect::<Vec<_>>()
        };
        let groups = |groups: &[TableTrackGroup]| {
            groups
                .iter()
                .map(|group| style(group.source))
                .collect::<Vec<_>>()
        };
        let in_axis = |style: TableAxisStyle| match axis {
            Axis::Inline => PerAxis::new(style, TableAxisStyle::default()),
            Axis::Block => PerAxis::new(TableAxisStyle::default(), style),
        };
        let hidden = |tracks: &[TableTrack]| {
            tracks
                .iter()
                .map(|track| track.source.is_some_and(is_hidden))
                .collect()
        };
        let cells = grid
            .cells
            .iter()
            .map(|cell| &by_box[&cell.source])
            .collect::<Vec<_>>();
        Self {
            styles: TableStyles {
                table: in_axis(table.style),
                spacing: PerAxis::new(table.spacing, table.spacing),
                is_fixed: table.fixed,
                percentages_widen: true,
                columns: tracks(&grid.columns),
                column_groups: groups(&grid.column_groups),
                rows: tracks(&grid.rows),
                row_groups: groups(&grid.row_groups),
                cells: cells
                    .iter()
                    .map(|part| TableCellStyle {
                        sizes: in_axis(part.style),
                        alignment: part.alignment,
                        contents_follow_height: part.follows_height,
                    })
                    .collect(),
                collapsed: CollapsedTracks {
                    rows: hidden(&grid.rows),
                    columns: hidden(&grid.columns),
                },
                ..TableStyles::default()
            },
            contents: cells
                .iter()
                .map(|part| match (axis, part.contents) {
                    (Axis::Inline, Some(contents)) => {
                        IntrinsicSizes::new(contents.start, contents.end).expect("sizes in order")
                    },
                    (Axis::Inline, None) => ONE_LETTER,
                    (Axis::Block, _) => IntrinsicSizes::ZERO,
                })
                .collect(),
            outputs: cells
                .iter()
                .map(|part| TableCellOutput {
                    content_block_size: part.contents.map_or(0.0, |contents| contents.start),
                    baselines: Baselines {
                        first: part.baseline,
                        last: part.baseline,
                    },
                })
                .collect(),
            names,
            grid,
        }
    }

    pub(super) fn columns(&self, containing: Option<f32>) -> TableColumns {
        size_table_columns(&self.grid, &self.styles, &self.contents, containing, 0.0)
    }

    pub(super) fn layout(&self) -> (TableColumns, TableBlockLayout) {
        let columns = self.columns(Some(800.0));
        let block = layout_table_block(
            &self.grid,
            &self.styles,
            &columns,
            PerAxis::new(Some(800.0), None),
            |request| self.outputs[request.cell],
        );
        (columns, block)
    }
}

pub(super) fn sizes(tracks: &TableTracks) -> Vec<f32> {
    tracks.iter().map(|track| track.size).collect()
}

pub(super) fn are_near(actual: &[f32], expected: &[f32]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(actual, expected)| (actual - expected).abs() < 0.05)
}
