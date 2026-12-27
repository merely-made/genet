use super::shape_input::ShapeInput;
use super::shaped::ShapedText;
use super::*;

pub(super) struct ShapeWorker {
    pub fonts: genet_fonts::FontSet,
    pub layout_context: LayoutContext<()>,
    scratch: parley::Layout<()>,
}

impl ShapeWorker {
    #[cfg(test)]
    pub(super) fn new() -> Self {
        Self::over(genet_fonts::FontSet::new())
    }

    pub(super) fn over(fonts: genet_fonts::FontSet) -> Self {
        Self {
            fonts,
            layout_context: LayoutContext::new(),
            scratch: parley::Layout::new(),
        }
    }

    pub(super) fn shape(&mut self, input: &ShapeInput) -> ShapedText {
        if input.text.is_empty() {
            return ShapedText::default();
        }
        let mut builder =
            self.layout_context
                .ranged_builder(self.fonts.context_mut(), &input.text, 1.0, true);
        input.apply(&mut builder);
        builder.build_into(&mut self.scratch, &input.text);
        self.scratch.break_all_lines(None);
        ShapedText::read(&self.scratch, &input.text, input.central_baseline)
    }
}
