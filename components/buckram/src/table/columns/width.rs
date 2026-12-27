use css_flow::LogicalAxis;

use crate::{BlockSizeValue, IntrinsicSizes, PerAxis, block::within_layout};

use super::{Column, TableStyles};
use crate::table::styles::percentage;

const WIDEST_BY_PERCENTAGES: f32 = 1_000_000.0;

pub(super) struct TableWidth<'a> {
    styles: &'a TableStyles,
    edges: f32,
    fixed: bool,
    narrowest: f32,
    widest: f32,
    fitting: f32,
}

impl<'a> TableWidth<'a> {
    pub(super) fn of(
        styles: &'a TableStyles,
        columns: &[Column],
        fixed: bool,
        edges: f32,
        around_columns: f32,
        caption_min: f32,
    ) -> Self {
        let around = |content: f32| within_layout(content + around_columns);
        let narrowest = around(least_size(columns, fixed)).max(caption_min);
        let widest = around(columns.iter().map(|column| column.max).sum()).max(narrowest);
        Self {
            styles,
            edges,
            fixed,
            narrowest,
            widest,
            fitting: if styles.percentages_widen {
                around(size_by_percentages(columns)).max(widest)
            } else {
                widest
            },
        }
    }

    pub(super) fn contribution(&self) -> IntrinsicSizes {
        let table = &self.styles.table.inline;
        let widest = if self.fixed && percentage(table.preferred).is_some() {
            self.widest.max(WIDEST_BY_PERCENTAGES)
        } else {
            self.fitting
        };
        let [min, max] = [self.narrowest, widest]
            .map(|content| self.limited(self.preferred(None).unwrap_or(content), None));
        IntrinsicSizes::new(min, max).expect("limited table sizes keep their order")
    }

    pub(super) fn used(&self, containing: Option<f32>) -> f32 {
        let size = self
            .preferred(containing)
            .unwrap_or_else(|| self.fit(containing));
        self.limited(size, containing)
    }

    fn fit(&self, containing: Option<f32>) -> f32 {
        containing.map_or(self.widest, |containing| {
            let margins = self.styles.outside(LogicalAxis::Inline, containing);
            self.fitting.min(containing - margins)
        })
    }

    fn limited(&self, size: f32, containing: Option<f32>) -> f32 {
        let table = &self.styles.table.inline;
        let limit = |value| self.size(value, containing);
        let minimum = limit(table.minimum).unwrap_or(0.0).max(self.narrowest);
        within_layout(
            size.min(limit(table.maximum).unwrap_or(f32::INFINITY))
                .max(minimum),
        )
    }

    fn preferred(&self, containing: Option<f32>) -> Option<f32> {
        match self.styles.table.inline.preferred {
            BlockSizeValue::MaxContent => Some(self.widest),
            size => self.size(size, containing),
        }
    }

    fn size(&self, value: BlockSizeValue, containing: Option<f32>) -> Option<f32> {
        match value {
            BlockSizeValue::Auto | BlockSizeValue::None => None,
            BlockSizeValue::MinContent => Some(self.narrowest),
            BlockSizeValue::MaxContent => Some(self.fitting),
            BlockSizeValue::FitContent => Some(self.fit(containing).max(self.narrowest)),
            BlockSizeValue::FitContentWithin(limit) => {
                Some(containing.map_or(self.widest, |containing| {
                    self.fitting
                        .min(limit.resolve(containing))
                        .max(self.narrowest)
                }))
            },
            BlockSizeValue::Length(_) | BlockSizeValue::Stretch => self.styles.border_box(
                LogicalAxis::Inline,
                value,
                PerAxis::new(containing, None),
                self.edges,
            ),
        }
    }
}

fn least_size(columns: &[Column], fixed: bool) -> f32 {
    columns
        .iter()
        .map(|column| {
            if fixed && column.constrained && column.percentage == 0.0 {
                column.max
            } else {
                column.min
            }
        })
        .sum()
}

fn size_by_percentages(columns: &[Column]) -> f32 {
    let mut size = 0.0_f32;
    let mut others = 0.0_f32;
    let mut percentages = 0.0_f32;
    for column in columns {
        if column.percentage > 0.0 {
            percentages += column.percentage;
            size = size.max((column.max - column.percentage_edges).max(0.0) / column.percentage);
        } else {
            others += column.max;
        }
    }
    if percentages > 0.0 && others > 0.0 {
        size = size.max(others / (1.0 - percentages).max(0.0));
    }
    size.min(WIDEST_BY_PERCENTAGES)
}
