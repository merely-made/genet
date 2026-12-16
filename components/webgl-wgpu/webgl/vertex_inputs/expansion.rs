// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl PrimitiveMode {
    pub(in crate::webgl) fn needs_index_expansion(self) -> bool {
        matches!(self, Self::LineLoop | Self::TriangleFan)
    }
}

impl WebGlContext {
    /// WebGPU has neither GL_LINE_LOOP nor GL_TRIANGLE_FAN. Expand each
    /// uninterrupted run into native list primitives, preserving the
    /// original vertex indices (including gl_VertexID on the array path).
    pub(in crate::webgl) fn expand_indices(
        &self,
        mode: PrimitiveMode,
        count: u32,
        indices: impl Iterator<Item = Option<u32>>,
    ) -> Result<Option<IndexedInput>, WebGlError> {
        let corners = match mode {
            PrimitiveMode::Points => u64::from(webgl_essl::lower::points::CORNERS),
            PrimitiveMode::LineLoop => 2,
            PrimitiveMode::TriangleFan => 3,
            _ => unreachable!("native topology needs no expansion"),
        };
        let limit = self.canvas.device.limits().max_buffer_size;
        let bytes = u64::from(count) * corners * 4;
        if bytes > limit {
            return Err(WebGlError::OutOfMemory);
        }
        let mut output = Vec::new();
        let capacity = usize::try_from(bytes).map_err(|_| WebGlError::OutOfMemory)?;
        output
            .try_reserve_exact(capacity)
            .map_err(|_| WebGlError::OutOfMemory)?;
        let mut first = None;
        let mut previous = None;
        let mut max_vertex = 0;
        let mut emit = |vertex: u32| output.extend_from_slice(&vertex.to_ne_bytes());
        for index in indices.chain(std::iter::once(None)) {
            let Some(index) = index else {
                if let (PrimitiveMode::LineLoop, Some(first), Some(last)) = (mode, first, previous)
                {
                    emit(last);
                    emit(first);
                }
                first = None;
                previous = None;
                continue;
            };
            max_vertex = max_vertex.max(u64::from(index));
            if mode == PrimitiveMode::Points {
                let corners = webgl_essl::lower::points::CORNERS;
                let base = index.checked_mul(corners).ok_or(WebGlError::OutOfMemory)?;
                let end = base.checked_add(corners).ok_or(WebGlError::OutOfMemory)?;
                for corner in base..end {
                    emit(corner);
                }
                continue;
            }
            let Some(start) = first else {
                first = Some(index);
                continue;
            };
            match (mode, previous) {
                (PrimitiveMode::LineLoop, prior) => {
                    emit(prior.unwrap_or(start));
                    emit(index);
                },
                (PrimitiveMode::TriangleFan, Some(prior)) => {
                    emit(start);
                    emit(prior);
                    emit(index);
                },
                _ => {},
            }
            previous = Some(index);
        }
        if output.is_empty() {
            return Ok(None);
        }
        let count = u32::try_from(output.len() / 4).map_err(|_| WebGlError::OutOfMemory)?;
        let buffer = crate::webgl::allocation::initialized(
            &self.canvas.device,
            "WebGL expanded primitive indices",
            &output,
            wgpu::BufferUsages::INDEX,
        )?;
        Ok(Some(IndexedInput {
            max_vertex,
            count,
            buffer,
            format: wgpu::IndexFormat::Uint32,
            offset: 0,
        }))
    }
}
