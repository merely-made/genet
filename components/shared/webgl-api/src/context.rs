// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Profile {
    #[default]
    WebGl1,
    WebGl2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextRequest {
    pub width: u32,
    pub height: u32,
    pub profile: Profile,
    pub attributes: ContextAttributes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextAttributes {
    pub alpha: bool,
    pub depth: bool,
    pub stencil: bool,
    pub antialias: bool,
    pub premultiplied_alpha: bool,
    pub preserve_drawing_buffer: bool,
    pub fail_if_major_performance_caveat: bool,
    pub desynchronized: bool,
    pub power_preference: PowerPreference,
}

impl Default for ContextAttributes {
    fn default() -> Self {
        Self {
            alpha: true,
            depth: true,
            stencil: false,
            antialias: true,
            premultiplied_alpha: true,
            preserve_drawing_buffer: false,
            fail_if_major_performance_caveat: false,
            desynchronized: false,
            power_preference: PowerPreference::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PowerPreference {
    #[default]
    Default,
    LowPower,
    HighPerformance,
}
