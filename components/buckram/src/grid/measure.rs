use css_flow::LogicalAxis;

use super::input::CalcSlot;
use super::lines::PerAxis;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Available {
    Definite(f32),
    MinContent,
    MaxContent,
}

impl Available {
    pub fn definite(self) -> Option<f32> {
        match self {
            Self::Definite(size) => Some(size),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeQuery {
    pub known: PerAxis<Option<f32>>,
    pub basis: PerAxis<Option<f32>>,
    pub available: PerAxis<Available>,
    pub content_sized: PerAxis<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemOutput {
    pub size: PerAxis<f32>,
    pub first_baseline: Option<f32>,
    pub last_baseline: Option<f32>,
}

pub trait ItemMeasure {
    fn inline_depends_on_block(&self, _item: usize) -> bool {
        true
    }

    fn measure(&mut self, item: usize, axis: LogicalAxis, query: SizeQuery) -> f32;

    fn layout(&mut self, item: usize, query: SizeQuery) -> ItemOutput;

    fn keyword_limits(
        &mut self,
        item: usize,
        axis: LogicalAxis,
        query: SizeQuery,
    ) -> [Option<f32>; 2];

    fn calc(&self, slot: CalcSlot, basis: f32) -> f32;
}
