// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::prepared::ShapeInput;
use super::*;

pub(super) struct ShapeWorker {
    pub fonts: genet_fonts::FontSet,
    pub layout_context: LayoutContext<Brush>,
}
pub(crate) struct UnbrokenText {
    pub(super) layout: parley::Layout<Brush>,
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
        }
    }
    pub(super) fn shape(&mut self, input: &ShapeInput) -> UnbrokenText {
        let mut builder = self.layout_context.ranged_builder(
            self.fonts.context_mut(),
            &input.text,
            f32::from_bits(input.scale),
            input.quantize,
        );
        input.apply(&mut builder);
        UnbrokenText {
            layout: builder.build(&input.text),
        }
    }
}
