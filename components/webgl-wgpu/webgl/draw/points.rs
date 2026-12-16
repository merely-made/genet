// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_essl::lower::points::CORNERS;

/// A single ordinary array draw can consume the original vertex buffers
/// directly, stepping once per quad. Otherwise preserve the GL instance
/// stream and replicate only vertex-rate columns, not uniforms or divisors.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(in crate::webgl) struct PointRaster {
    pub(in crate::webgl) viewport: [u32; 2],
    pub(in crate::webgl) direct: bool,
}

impl WebGlContext {
    pub(super) fn point_raster(
        &self,
        mode: PrimitiveMode,
        program: &TranslatedProgram,
        single_array: bool,
    ) -> Option<PointRaster> {
        if mode != PrimitiveMode::Points || !program.point_raster {
            return None;
        }
        let direct = single_array
            && !self
                .vertex_array()
                .attribs
                .iter()
                .any(|a| a.enabled && a.divisor != 0);
        Some(PointRaster {
            viewport: [self.viewport[2] as u32, self.viewport[3] as u32],
            direct,
        })
    }

    pub(super) fn configure_points(&self, mode: PrimitiveMode, key: &mut VertexPipelineKey) {
        if mode != PrimitiveMode::Points {
            return;
        }
        key.polygon_mode = wgpu::PolygonMode::Fill;
        key.cull_face = None;
        // Points always use front stencil state and report front-facing.
        key.front_face = if key.image_rows {
            wgpu::FrontFace::Cw
        } else {
            wgpu::FrontFace::Ccw
        };
        if let Some(points) = key.point_raster {
            key.topology = wgpu::PrimitiveTopology::TriangleList;
            if points.direct {
                for layout in &mut key.attribute_layouts {
                    layout.per_instance = true;
                }
            }
        }
    }
}

impl PointRaster {
    pub(super) fn draw(
        self,
        pass: &mut wgpu::RenderPass<'_>,
        first: u32,
        end: u32,
        instances: u32,
    ) {
        if self.direct {
            pass.draw(0..CORNERS, first..end);
        } else {
            pass.draw(first * CORNERS..end * CORNERS, 0..instances);
        }
    }
}
