use std::sync::Arc;

use crate::LogicalAxis;

use super::lines::{LinePair, PerAxis};

pub type GridName = Arc<str>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridLength {
    Px(f32),
    Percent(f32),
    Calc(CalcSlot),
}

impl GridLength {
    pub const ZERO: Self = Self::Px(0.0);

    pub fn uses_percentage(self) -> bool {
        !matches!(self, Self::Px(_))
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CalcSlot(pub usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MinTrackBreadth {
    Auto,
    MinContent,
    MaxContent,
    Length(GridLength),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaxTrackBreadth {
    Auto,
    MinContent,
    MaxContent,
    Length(GridLength),
    Fraction(f32),
    FitContent(GridLength),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackSize {
    pub min: MinTrackBreadth,
    pub max: MaxTrackBreadth,
}

impl TrackSize {
    pub const AUTO: Self = Self {
        min: MinTrackBreadth::Auto,
        max: MaxTrackBreadth::Auto,
    };

    pub const fn fixed(length: GridLength) -> Self {
        Self {
            min: MinTrackBreadth::Length(length),
            max: MaxTrackBreadth::Length(length),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepeatCount {
    Count(u16),
    AutoFill,
    AutoFit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Repetition {
    pub count: RepeatCount,
    pub tracks: Box<[TrackSize]>,
    pub line_names: Box<[Box<[GridName]>]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TemplateEntry {
    Track(TrackSize),
    Repeat(Repetition),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridTemplate {
    pub entries: Box<[TemplateEntry]>,
    pub line_names: Box<[Box<[GridName]>]>,
}

impl GridTemplate {
    pub fn names_before(&self, entry: usize) -> &[GridName] {
        self.line_names.get(entry).map_or(&[], |names| names)
    }

    pub fn auto_repetition(&self) -> Option<&Repetition> {
        self.entries.iter().find_map(|entry| match entry {
            TemplateEntry::Repeat(repeat)
                if matches!(repeat.count, RepeatCount::AutoFill | RepeatCount::AutoFit) =>
            {
                Some(repeat)
            },
            _ => None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NamedArea {
    pub name: GridName,
    pub columns: LinePair<u16>,
    pub rows: LinePair<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAreas {
    pub areas: Box<[NamedArea]>,
    pub column_count: u16,
    pub row_count: u16,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GridAutoFlow {
    #[default]
    Row,
    Column,
    RowDense,
    ColumnDense,
}

impl GridAutoFlow {
    pub const fn primary_axis(self) -> LogicalAxis {
        match self {
            Self::Row | Self::RowDense => LogicalAxis::Inline,
            Self::Column | Self::ColumnDense => LogicalAxis::Block,
        }
    }

    pub const fn is_dense(self) -> bool {
        matches!(self, Self::RowDense | Self::ColumnDense)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum GridPlacement {
    #[default]
    Auto,
    Line(i16),
    NamedLine(GridName, i16),
    Span(u16),
    NamedSpan(GridName, u16),
}

impl GridPlacement {
    pub fn is_named(&self) -> bool {
        matches!(self, Self::NamedLine(..) | Self::NamedSpan(..))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridContainerInput {
    pub templates: PerAxis<GridTemplate>,
    pub auto_tracks: PerAxis<Box<[TrackSize]>>,
    pub areas: Option<GridAreas>,
    pub auto_flow: GridAutoFlow,
    pub gaps: PerAxis<GridLength>,
    pub content_alignment: PerAxis<ContentAlignment>,
    pub items_alignment: PerAxis<SelfAlignment>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ContentPosition {
    #[default]
    Normal,
    Start,
    End,
    Center,
    Stretch,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ContentAlignment {
    pub position: ContentPosition,
    pub safe: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SelfPosition {
    #[default]
    Auto,
    Normal,
    Start,
    End,
    Center,
    Stretch,
    Baseline,
    LastBaseline,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SelfAlignment {
    pub position: SelfPosition,
    pub safe: bool,
}

impl Default for GridLength {
    fn default() -> Self {
        Self::ZERO
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridItemInput {
    pub placement: PerAxis<LinePair<GridPlacement>>,
    pub alignment: PerAxis<SelfAlignment>,
}
