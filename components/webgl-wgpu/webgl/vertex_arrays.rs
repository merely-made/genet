// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::shader::VertexScalar;
use webgl_api::{Command, Reply, UniformValue, VertexAttribIntegerCommand};

#[derive(Clone, Copy)]
pub(super) enum GenericVertexAttrib {
    Float([f32; 4]),
    Sint([i32; 4]),
    Uint([u32; 4]),
}

impl Default for GenericVertexAttrib {
    fn default() -> Self {
        Self::Float([0.0, 0.0, 0.0, 1.0])
    }
}

#[derive(Clone, Copy)]
pub(super) struct VertexAttribState {
    pub(super) enabled: bool,
    pub(super) buffer: Option<WebGlBufferId>,
    pub(super) size: u32,
    pub(super) ty: u32,
    pub(super) normalized: bool,
    pub(super) scalar: VertexScalar,
    pub(super) stride: u64,
    pub(super) offset: u64,
    pub(super) divisor: u32,
}

impl Default for VertexAttribState {
    fn default() -> Self {
        Self {
            enabled: false,
            buffer: None,
            size: 4,
            ty: 0x1406,
            normalized: false,
            scalar: VertexScalar::Float,
            stride: 0,
            offset: 0,
            divisor: 0,
        }
    }
}

impl VertexAttribState {
    pub(super) fn element_index(self, vertex: u64, instance: u64) -> u64 {
        match self.divisor {
            0 => vertex,
            divisor => instance / u64::from(divisor),
        }
    }
}

#[derive(Default)]
pub(super) struct VertexArrayState {
    pub(super) attribs: [VertexAttribState; MAX_VERTEX_ATTRIBS],
    pub(super) element_buffer: Option<WebGlBufferId>,
    ever_bound: bool,
}

impl VertexArrayState {
    pub(super) fn references(&self, buffer: WebGlBufferId) -> bool {
        self.element_buffer == Some(buffer)
            || self
                .attribs
                .iter()
                .any(|attrib| attrib.buffer == Some(buffer))
    }
}

impl WebGlContext {
    pub(super) fn execute_vertex_attrib_command(
        &mut self,
        command: Command,
    ) -> Result<Reply, WebGlError> {
        use Command::*;
        let reply = match command {
            EnableVertexAttribArray(index) | DisableVertexAttribArray(index) => {
                self.set_vertex_attrib_array(index, matches!(command, EnableVertexAttribArray(_)))?;
                Reply::None
            },
            VertexAttrib { index, values } => {
                self.set_generic_attrib(index, GenericVertexAttrib::Float(values))?;
                Reply::None
            },
            VertexAttribList {
                index,
                width,
                values,
            } => {
                if !(1..=4).contains(&width) || values.len() < width as usize {
                    return Err(WebGlError::InvalidValue);
                }
                let mut attrib = [0.0, 0.0, 0.0, 1.0];
                attrib[..width as usize].copy_from_slice(&values[..width as usize]);
                self.set_generic_attrib(index, GenericVertexAttrib::Float(attrib))?;
                Reply::None
            },
            GetVertexAttrib { index, pname } => self.get_vertex_attrib(index, pname)?,
            GetVertexAttribOffset { index, pname } => {
                self.get_vertex_attrib_offset(index, pname)?
            },
            VertexAttribDivisor { index, divisor } => {
                let attrib = self
                    .vertex_array_mut()
                    .attribs
                    .get_mut(index as usize)
                    .ok_or(WebGlError::InvalidValue)?;
                attrib.divisor = divisor;
                Reply::None
            },
            VertexAttribPointer {
                index,
                size,
                ty,
                normalized,
                stride,
                offset,
            } => {
                self.set_attrib_pointer(
                    index,
                    pointer_state(size, ty, normalized, stride, offset, VertexScalar::Float)?,
                )?;
                Reply::None
            },
            VertexAttribInteger(command) => {
                self.set_integer_attrib(command)?;
                Reply::None
            },
            _ => unreachable!("only this command family reaches the dispatcher"),
        };
        Ok(reply)
    }

    fn set_integer_attrib(
        &mut self,
        command: VertexAttribIntegerCommand,
    ) -> Result<(), WebGlError> {
        if self.profile != Profile::WebGl2 {
            return Err(WebGlError::InvalidOperation);
        }
        match command {
            VertexAttribIntegerCommand::Pointer {
                index,
                size,
                ty,
                stride,
                offset,
            } => {
                let scalar = match ty {
                    0x1400 | 0x1402 | 0x1404 => VertexScalar::Sint,
                    0x1401 | 0x1403 | 0x1405 => VertexScalar::Uint,
                    _ => return Err(WebGlError::InvalidEnum),
                };
                self.set_attrib_pointer(
                    index,
                    pointer_state(size, ty, false, stride, offset, scalar)?,
                )
            },
            VertexAttribIntegerCommand::Value {
                index,
                signed,
                words,
            } => {
                let (words, _) = words
                    .split_first_chunk::<4>()
                    .ok_or(WebGlError::InvalidValue)?;
                let value = if signed {
                    GenericVertexAttrib::Sint(words.map(|word| word as i32))
                } else {
                    GenericVertexAttrib::Uint(*words)
                };
                self.set_generic_attrib(index, value)
            },
        }
    }

    pub(super) fn reset_vertex_arrays(&mut self) {
        self.default_vertex_array = VertexArrayState::default();
        self.vertex_arrays.clear();
        self.bound_vertex_array = None;
        self.generic_attribs = [GenericVertexAttrib::default(); MAX_VERTEX_ATTRIBS];
    }

    pub(super) fn vertex_array(&self) -> &VertexArrayState {
        match self.bound_vertex_array {
            Some(id) => &self.vertex_arrays[&id],
            None => &self.default_vertex_array,
        }
    }

    pub(super) fn vertex_array_mut(&mut self) -> &mut VertexArrayState {
        match self.bound_vertex_array {
            Some(id) => self.vertex_arrays.get_mut(&id).expect("bound VAO is live"),
            None => &mut self.default_vertex_array,
        }
    }

    pub(super) fn create_vertex_array(&mut self) -> ObjectId {
        let id = self.allocate_object(ObjectKind::VertexArray);
        self.vertex_arrays.insert(id, VertexArrayState::default());
        id
    }

    pub(super) fn bind_vertex_array(&mut self, id: ObjectId) -> Result<(), WebGlError> {
        if id == ObjectId::NULL {
            self.bound_vertex_array = None;
        } else {
            let vao = self
                .vertex_arrays
                .get_mut(&id)
                .ok_or(WebGlError::InvalidOperation)?;
            vao.ever_bound = true;
            self.bound_vertex_array = Some(id);
        }
        Ok(())
    }

    pub(super) fn is_vertex_array(&self, id: ObjectId) -> bool {
        self.vertex_arrays
            .get(&id)
            .is_some_and(|vao| vao.ever_bound)
    }

    pub(super) fn delete_vertex_array(&mut self, id: ObjectId) {
        if self.bound_vertex_array == Some(id) {
            self.bound_vertex_array = None;
        }
        self.vertex_arrays.remove(&id);
    }

    pub(super) fn detach_deleted_buffer(&mut self, buffer: WebGlBufferId) {
        if self.bound_array_buffer == Some(buffer) {
            self.bound_array_buffer = None;
        }
        if self.bound_pixel_unpack_buffer == Some(buffer) {
            self.bound_pixel_unpack_buffer = None;
        }
        if self.bound_pixel_pack_buffer == Some(buffer) {
            self.bound_pixel_pack_buffer = None;
        }
        let vao = self.vertex_array_mut();
        if vao.element_buffer == Some(buffer) {
            vao.element_buffer = None;
        }
        for attrib in &mut vao.attribs {
            if attrib.buffer == Some(buffer) {
                attrib.buffer = None;
            }
        }
    }

    pub(super) fn set_vertex_attrib_array(
        &mut self,
        index: u32,
        enabled: bool,
    ) -> Result<(), WebGlError> {
        let attrib = self
            .vertex_array_mut()
            .attribs
            .get_mut(index as usize)
            .ok_or(WebGlError::InvalidValue)?;
        attrib.enabled = enabled;
        Ok(())
    }

    fn set_generic_attrib(
        &mut self,
        index: u32,
        values: GenericVertexAttrib,
    ) -> Result<(), WebGlError> {
        let attrib = self
            .generic_attribs
            .get_mut(index as usize)
            .ok_or(WebGlError::InvalidValue)?;
        *attrib = values;
        Ok(())
    }

    pub(super) fn generic_vertex_words(
        &self,
        index: Option<usize>,
        shader_scalar: VertexScalar,
    ) -> Result<[u32; 4], WebGlError> {
        let value = match (
            index.map(|index| self.generic_attribs[index]),
            shader_scalar,
        ) {
            (Some(GenericVertexAttrib::Float(values)), VertexScalar::Float) => {
                values.map(f32::to_bits)
            },
            (Some(GenericVertexAttrib::Sint(values)), VertexScalar::Sint) => {
                values.map(|value| value as u32)
            },
            (Some(GenericVertexAttrib::Uint(values)), VertexScalar::Uint) => values,
            // Unused shader inputs have no authored location or setter to validate.
            (None, VertexScalar::Float) => [0, 0, 0, 1.0f32.to_bits()],
            (None, _) => [0, 0, 0, 1],
            _ => return Err(WebGlError::InvalidOperation),
        };
        Ok(value)
    }

    pub(super) fn get_vertex_attrib(&self, index: u32, pname: u32) -> Result<Reply, WebGlError> {
        let attrib = self
            .vertex_array()
            .attribs
            .get(index as usize)
            .ok_or(WebGlError::InvalidValue)?;
        Ok(match pname {
            0x8622 => Reply::Bool(attrib.enabled),
            0x8623 => Reply::Int(i64::from(attrib.size)),
            0x8624 => Reply::Int(attrib.stride as i64),
            0x8625 => Reply::Int(i64::from(attrib.ty)),
            0x8626 => match self.generic_attribs[index as usize] {
                GenericVertexAttrib::Float(value) => Reply::Float4(value),
                GenericVertexAttrib::Sint(value) => {
                    Reply::Uniform(UniformValue::Int(value.to_vec()))
                },
                GenericVertexAttrib::Uint(value) => Reply::UIntList(value.to_vec()),
            },
            0x886a => Reply::Bool(attrib.normalized),
            0x889f => buffer_binding(attrib.buffer),
            0x88fd if self.profile == Profile::WebGl2 => {
                Reply::Bool(attrib.scalar != VertexScalar::Float)
            },
            0x88fe if self.has_instancing() => Reply::Int(i64::from(attrib.divisor)),
            _ => return Err(WebGlError::InvalidEnum),
        })
    }

    pub(super) fn get_vertex_attrib_offset(
        &self,
        index: u32,
        pname: u32,
    ) -> Result<Reply, WebGlError> {
        let attrib = self
            .vertex_array()
            .attribs
            .get(index as usize)
            .ok_or(WebGlError::InvalidValue)?;
        if pname != 0x8645 {
            return Err(WebGlError::InvalidEnum);
        }
        Ok(Reply::Int(attrib.offset as i64))
    }

    pub(super) fn set_attrib_pointer(
        &mut self,
        index: u32,
        pointer: VertexAttribState,
    ) -> Result<(), WebGlError> {
        let width = scalar_size(pointer.ty, self.profile).ok_or(WebGlError::InvalidEnum)?;
        if !(1..=4).contains(&pointer.size) || pointer.stride > 255 {
            return Err(WebGlError::InvalidValue);
        }
        if packed_type(pointer.ty) && pointer.size != 4 {
            return Err(WebGlError::InvalidOperation);
        }
        if pointer.stride % width != 0 || pointer.offset % width != 0 {
            return Err(WebGlError::InvalidOperation);
        }
        let buffer = self.bound_array_buffer;
        if buffer.is_none() && pointer.offset != 0 {
            return Err(WebGlError::InvalidOperation);
        }
        let attrib = self
            .vertex_array_mut()
            .attribs
            .get_mut(index as usize)
            .ok_or(WebGlError::InvalidValue)?;
        *attrib = VertexAttribState {
            enabled: attrib.enabled,
            divisor: attrib.divisor,
            buffer,
            ..pointer
        };
        Ok(())
    }
}

fn pointer_state(
    size: i32,
    ty: u32,
    normalized: bool,
    stride: i32,
    offset: i64,
    scalar: VertexScalar,
) -> Result<VertexAttribState, WebGlError> {
    if size < 0 || stride < 0 || offset < 0 {
        return Err(WebGlError::InvalidValue);
    }
    Ok(VertexAttribState {
        size: size as u32,
        ty,
        normalized,
        scalar,
        stride: stride as u64,
        offset: offset as u64,
        ..Default::default()
    })
}

pub(super) fn buffer_binding(buffer: Option<WebGlBufferId>) -> Reply {
    buffer.map_or(Reply::Null, |id| Reply::Object(ObjectId(id.0)))
}

pub(super) fn scalar_size(ty: u32, profile: Profile) -> Option<u64> {
    match ty {
        0x1400 | 0x1401 => Some(1),
        0x1402 | 0x1403 => Some(2),
        0x1406 => Some(4),
        0x140b if profile == Profile::WebGl2 => Some(2),
        0x1404 | 0x1405 | 0x8d9f | 0x8368 if profile == Profile::WebGl2 => Some(4),
        _ => None,
    }
}

pub(super) fn packed_type(ty: u32) -> bool {
    matches!(ty, 0x8d9f | 0x8368)
}
