// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{Profile, WebGlContext, WebGlError, extensions::STANDARD_DERIVATIVES};
use webgl_api::Reply;

pub(super) const DERIVATIVE: u32 = 0x8b8b;
const GENERATE_MIPMAP: u32 = 0x8192;
const DONT_CARE: u32 = 0x1100;
const FASTEST: u32 = 0x1101;
const NICEST: u32 = 0x1102;

pub(super) struct Hints {
    mipmap: u32,
    derivative: u32,
}

impl Default for Hints {
    fn default() -> Self {
        Self {
            mipmap: DONT_CARE,
            derivative: DONT_CARE,
        }
    }
}

impl WebGlContext {
    fn derivative_hint_available(&self) -> bool {
        self.profile == Profile::WebGl2 || self.extensions.has(STANDARD_DERIVATIVES)
    }

    pub(super) fn hint_parameter(&self, target: u32) -> Option<u32> {
        match target {
            GENERATE_MIPMAP => Some(self.hints.mipmap),
            DERIVATIVE if self.derivative_hint_available() => Some(self.hints.derivative),
            _ => None,
        }
    }

    pub(super) fn set_hint(&mut self, target: u32, mode: u32) -> Result<Reply, WebGlError> {
        if !matches!(mode, DONT_CARE | FASTEST | NICEST) {
            return Err(WebGlError::InvalidEnum);
        }
        // Quality hints are advisory. The GPU retains its native derivative
        // and mipmap algorithms; the GL state still round-trips the mode.
        match target {
            GENERATE_MIPMAP => self.hints.mipmap = mode,
            DERIVATIVE if self.derivative_hint_available() => self.hints.derivative = mode,
            _ => return Err(WebGlError::InvalidEnum),
        }
        Ok(Reply::None)
    }
}
