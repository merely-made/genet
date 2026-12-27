use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineBox {
    pub size: AlgorithmSize<f32>,
    pub contribution: Option<IntrinsicSizes>,
    pub baselines: Baselines,
}

pub trait InlineContent {
    fn line_inline_size(&self, inline_size: f32) -> f32 {
        inline_size
    }

    fn swap_line_boxes(&mut self, _boxes: Vec<LineBox>) -> Vec<LineBox> {
        Vec::new()
    }

    fn settle(&mut self, _line_constraints: Option<&FloatLineConstraints>) {}

    fn baselines(&self, _size: AlgorithmSize<f32>) -> Baselines {
        Baselines::default()
    }

    fn column_lines(&self, _size: AlgorithmSize<f32>) -> crate::ColumnLineMeasure {
        crate::ColumnLineMeasure::default()
    }

    fn first_line_inline_size(&self, widest: f32) -> Option<f32> {
        Some(widest)
    }
}

pub(super) struct LineHooks<Context> {
    line_inline_size: fn(&Context, f32) -> f32,
    swap_line_boxes: fn(&mut Context, Vec<LineBox>) -> Vec<LineBox>,
    settle: fn(&mut Context, Option<&FloatLineConstraints>),
    baselines: fn(&Context, AlgorithmSize<f32>) -> Baselines,
    column_lines: fn(&Context, AlgorithmSize<f32>) -> crate::ColumnLineMeasure,
    first_line_inline_size: fn(&Context, f32) -> Option<f32>,
}

impl<Context> Clone for LineHooks<Context> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Context> Copy for LineHooks<Context> {}

impl<Context: InlineContent> LineHooks<Context> {
    pub(super) const NEW: Self = Self {
        line_inline_size: Context::line_inline_size,
        swap_line_boxes: Context::swap_line_boxes,
        settle: Context::settle,
        baselines: Context::baselines,
        column_lines: Context::column_lines,
        first_line_inline_size: Context::first_line_inline_size,
    };
}

pub(super) trait LeafContent {
    fn measure(
        &mut self,
        leaf: AlgorithmNodeId,
        known: AlgorithmSize<Option<f32>>,
        available: AlgorithmSize<AlgorithmAvailableSpace>,
        line_constraints: Option<&FloatLineConstraints>,
    ) -> AlgorithmSize<f32>;

    fn line_inline_size(&self, _leaf: AlgorithmNodeId, inline_size: f32) -> f32 {
        inline_size
    }

    fn swap_line_boxes(&mut self, _leaf: AlgorithmNodeId, _boxes: Vec<LineBox>) -> Vec<LineBox> {
        Vec::new()
    }

    fn settle(&mut self, _leaf: AlgorithmNodeId, _line_constraints: Option<&FloatLineConstraints>) {
    }

    fn baselines(&self, _leaf: AlgorithmNodeId, _size: AlgorithmSize<f32>) -> Baselines {
        Baselines::default()
    }

    fn column_lines(
        &self,
        _leaf: AlgorithmNodeId,
        _size: AlgorithmSize<f32>,
    ) -> crate::ColumnLineMeasure {
        crate::ColumnLineMeasure::default()
    }

    fn first_line_inline_size(&self, _leaf: AlgorithmNodeId, widest: f32) -> Option<f32> {
        Some(widest)
    }
}

pub(super) struct Contents<'a, Context, Measure> {
    pub(super) contexts: &'a mut [Option<Context>],
    pub(super) hooks: Option<LineHooks<Context>>,
    pub(super) measure: Measure,
}

impl<Context, Measure> Contents<'_, Context, Measure> {
    fn read<T>(
        &self,
        leaf: AlgorithmNodeId,
        read: impl FnOnce(LineHooks<Context>, &Context) -> T,
    ) -> Option<T> {
        Some(read(self.hooks?, self.contexts[leaf.index()].as_ref()?))
    }
}

impl<Context, Measure> LeafContent for Contents<'_, Context, Measure>
where
    Measure: FnMut(
        AlgorithmSize<Option<f32>>,
        AlgorithmSize<AlgorithmAvailableSpace>,
        AlgorithmNodeId,
        Option<&mut Context>,
        Option<&FloatLineConstraints>,
    ) -> AlgorithmSize<f32>,
{
    fn measure(
        &mut self,
        leaf: AlgorithmNodeId,
        known: AlgorithmSize<Option<f32>>,
        available: AlgorithmSize<AlgorithmAvailableSpace>,
        line_constraints: Option<&FloatLineConstraints>,
    ) -> AlgorithmSize<f32> {
        let context = self.contexts[leaf.index()].as_mut();
        (self.measure)(known, available, leaf, context, line_constraints)
    }

    fn line_inline_size(&self, leaf: AlgorithmNodeId, inline_size: f32) -> f32 {
        self.read(leaf, |hooks, context| {
            (hooks.line_inline_size)(context, inline_size)
        })
        .unwrap_or(inline_size)
    }

    fn swap_line_boxes(&mut self, leaf: AlgorithmNodeId, boxes: Vec<LineBox>) -> Vec<LineBox> {
        self.hooks
            .zip(self.contexts[leaf.index()].as_mut())
            .map_or_else(Vec::new, |(hooks, context)| {
                (hooks.swap_line_boxes)(context, boxes)
            })
    }

    fn settle(&mut self, leaf: AlgorithmNodeId, line_constraints: Option<&FloatLineConstraints>) {
        if let Some((hooks, context)) = self.hooks.zip(self.contexts[leaf.index()].as_mut()) {
            (hooks.settle)(context, line_constraints);
        }
    }

    fn baselines(&self, leaf: AlgorithmNodeId, size: AlgorithmSize<f32>) -> Baselines {
        self.read(leaf, |hooks, context| (hooks.baselines)(context, size))
            .unwrap_or_default()
    }

    fn column_lines(
        &self,
        leaf: AlgorithmNodeId,
        size: AlgorithmSize<f32>,
    ) -> crate::ColumnLineMeasure {
        self.read(leaf, |hooks, context| (hooks.column_lines)(context, size))
            .unwrap_or_default()
    }

    fn first_line_inline_size(&self, leaf: AlgorithmNodeId, widest: f32) -> Option<f32> {
        self.read(leaf, |hooks, context| {
            (hooks.first_line_inline_size)(context, widest)
        })
        .unwrap_or(Some(widest))
    }
}
