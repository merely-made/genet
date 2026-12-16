// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use webgl_api::{Command, Reply};

impl WebGlContext {
    pub(in crate::webgl) fn execute_draw_command(
        &mut self,
        command: Command,
    ) -> Result<Reply, WebGlError> {
        use Command::*;
        let reply = match command {
            DrawArrays { mode, first, count } => {
                let mode = primitive(mode)?;
                if first < 0 || count < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                self.draw_arrays(mode, first as u32, count as u32);
                Reply::None
            },
            DrawArraysInstanced {
                mode,
                first,
                count,
                instances,
            } => {
                let mode = primitive(mode)?;
                if first < 0 || count < 0 || instances < 0 {
                    return Err(WebGlError::InvalidValue);
                }
                self.validate_angle_stream()?;
                self.draw_array_instances(mode, first as u32, count as u32, instances as u32);
                Reply::None
            },
            DrawElements {
                mode,
                count,
                ty,
                offset,
            } => {
                self.indexed_command(mode, count, ty, offset, 1, false)?;
                Reply::None
            },
            DrawElementsInstanced {
                mode,
                count,
                ty,
                offset,
                instances,
            } => {
                self.indexed_command(mode, count, ty, offset, instances, true)?;
                Reply::None
            },
            _ => unreachable!("only this command family reaches the dispatcher"),
        };
        Ok(reply)
    }

    fn validate_angle_stream(&self) -> Result<(), WebGlError> {
        if self.profile == Profile::WebGl2 {
            return Ok(());
        }
        let vao = self.vertex_array();
        let per_vertex_stream = self
            .current_program
            .and_then(|id| self.programs.get(&id))
            .is_some_and(|program| {
                program.attribute_locations.iter().flatten().any(|&index| {
                    let attrib = vao.attribs[index as usize];
                    attrib.enabled && attrib.divisor == 0
                })
            });
        if per_vertex_stream {
            Ok(())
        } else {
            Err(WebGlError::InvalidOperation)
        }
    }

    fn indexed_command(
        &mut self,
        mode: u32,
        count: i32,
        ty: u32,
        offset: i64,
        instances: i32,
        instanced: bool,
    ) -> Result<(), WebGlError> {
        let mode = primitive(mode)?;
        let index_type = match ty {
            0x1401 => IndexType::UnsignedByte,
            0x1403 => IndexType::UnsignedShort,
            0x1405
                if self.profile == Profile::WebGl2
                    || self.extensions.has(extensions::INDEX_UINT) =>
            {
                IndexType::UnsignedInt
            },
            _ => return Err(WebGlError::InvalidEnum),
        };
        if count < 0 || offset < 0 || instances < 0 {
            return Err(WebGlError::InvalidValue);
        }
        if instanced {
            if self.profile == Profile::WebGl1 && self.vertex_array().element_buffer.is_none() {
                return Err(WebGlError::InvalidOperation);
            }
            self.validate_angle_stream()?;
        }
        self.draw_element_instances(
            mode,
            count as u32,
            index_type,
            offset as u64,
            instances as u32,
        );
        Ok(())
    }
}

fn primitive(mode: u32) -> Result<PrimitiveMode, WebGlError> {
    match mode {
        0x0000 => Ok(PrimitiveMode::Points),
        0x0001 => Ok(PrimitiveMode::Lines),
        0x0002 => Ok(PrimitiveMode::LineLoop),
        0x0003 => Ok(PrimitiveMode::LineStrip),
        0x0004 => Ok(PrimitiveMode::Triangles),
        0x0005 => Ok(PrimitiveMode::TriangleStrip),
        0x0006 => Ok(PrimitiveMode::TriangleFan),
        _ => Err(WebGlError::InvalidEnum),
    }
}
