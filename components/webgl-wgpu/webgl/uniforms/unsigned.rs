// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) const UINT_KINDS: [UniformKind; 4] = [
    UniformKind::Uint,
    UniformKind::Uint2,
    UniformKind::Uint3,
    UniformKind::Uint4,
];

impl WebGlContext {
    pub(in crate::webgl) fn dispatch_uint_uniform(
        &mut self,
        command: Command,
    ) -> Result<(), WebGlError> {
        use Command::*;
        match command {
            Uniform1ui { location, value } => self.set_uint_uniform(location, 1, &[value]),
            Uniform2ui { location, values } => self.set_uint_uniform(location, 2, &values),
            Uniform3ui { location, values } => self.set_uint_uniform(location, 3, &values),
            Uniform4ui { location, values } => self.set_uint_uniform(location, 4, &values),
            Uniform1uiv { location, data } => self.set_uint_list(location, 1, data),
            Uniform2uiv { location, data } => self.set_uint_list(location, 2, data),
            Uniform3uiv { location, data } => self.set_uint_list(location, 3, data),
            Uniform4uiv { location, data } => self.set_uint_list(location, 4, data),
            _ => unreachable!("only unsigned uniform commands reach this dispatcher"),
        }
    }

    fn set_uint_uniform(
        &mut self,
        handle: ObjectId,
        rows: usize,
        values: &[u32],
    ) -> Result<(), WebGlError> {
        if let Some(location) = self.checked_uniform(handle)? {
            self.store_uint_values(location, rows, values)?;
        }
        Ok(())
    }

    fn set_uint_list(
        &mut self,
        handle: ObjectId,
        rows: usize,
        data: UniformList<u32>,
    ) -> Result<(), WebGlError> {
        let Some(location) = self.checked_uniform(handle)? else {
            return Ok(());
        };
        self.store_uint_values(location, rows, uniform_list_slice(&data)?)
    }

    fn store_uint_values(
        &mut self,
        location: WebGlUniformLocation,
        rows: usize,
        values: &[u32],
    ) -> Result<(), WebGlError> {
        if values.is_empty() || !values.len().is_multiple_of(rows) {
            return Err(WebGlError::InvalidValue);
        }
        let bytes: Vec<u8> = values
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect();
        self.store_uniform_values(location, UINT_KINDS[rows - 1], &bytes, rows, 1);
        Ok(())
    }
}
