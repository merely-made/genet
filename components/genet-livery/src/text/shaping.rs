// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::prepared::ShapeInput;
use super::*;

pub(super) struct ShapeWorker {
    pub font_context: FontContext,
    pub layout_context: LayoutContext<Brush>,
}
pub(crate) struct UnbrokenText {
    pub(super) layout: parley::Layout<Brush>,
}
impl ShapeWorker {
    pub(super) fn new() -> Self {
        Self {
            font_context: FontContext::new(),
            layout_context: LayoutContext::new(),
        }
    }
    pub(super) fn shape(&mut self, input: &ShapeInput) -> UnbrokenText {
        let mut builder = self.layout_context.ranged_builder(
            &mut self.font_context,
            &input.text,
            f32::from_bits(input.scale),
            input.quantize,
        );
        input.apply(&mut builder);
        #[allow(unused_mut)]
        let mut layout = builder.build(&input.text);
        #[cfg(feature = "shared-buffer-diagnostic")]
        if crate::shared_buffer_diagnostic::shared() {
            layout.diagnostic_share_shaping_buffers();
            #[cfg(all(
                feature = "shared-buffer-observe",
                feature = "parallel-text",
                not(target_arch = "wasm32")
            ))]
            crate::shared_buffer_diagnostic::record_worker_shape();
        }
        UnbrokenText { layout }
    }
}
