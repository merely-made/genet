// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::{Profile, WebGlContext, WebGlError, extensions};
use webgl_api::{BlendCommand, Reply};
use wgpu::{BlendFactor as NativeFactor, BlendOperation, TextureFormat};

#[repr(u32)]
#[derive(Clone, Copy)]
enum Equation {
    Add = 0x8006,
    Min = 0x8007,
    Max = 0x8008,
    Subtract = 0x800a,
    ReverseSubtract = 0x800b,
}

impl Equation {
    fn parse(value: u32, minmax: bool) -> Result<Self, WebGlError> {
        Ok(match value {
            0x8006 => Self::Add,
            0x8007 if minmax => Self::Min,
            0x8008 if minmax => Self::Max,
            0x800a => Self::Subtract,
            0x800b => Self::ReverseSubtract,
            _ => return Err(WebGlError::InvalidEnum),
        })
    }
}

#[repr(u32)]
#[derive(Clone, Copy)]
enum Factor {
    Zero = 0,
    One = 1,
    SrcColor = 0x0300,
    OneMinusSrcColor = 0x0301,
    SrcAlpha = 0x0302,
    OneMinusSrcAlpha = 0x0303,
    DstAlpha = 0x0304,
    OneMinusDstAlpha = 0x0305,
    DstColor = 0x0306,
    OneMinusDstColor = 0x0307,
    SrcAlphaSaturate = 0x0308,
    ConstantColor = 0x8001,
    OneMinusConstantColor = 0x8002,
    ConstantAlpha = 0x8003,
    OneMinusConstantAlpha = 0x8004,
}

impl Factor {
    fn parse(value: u32, allow_saturate: bool) -> Result<Self, WebGlError> {
        Ok(match value {
            0 => Self::Zero,
            1 => Self::One,
            0x0300 => Self::SrcColor,
            0x0301 => Self::OneMinusSrcColor,
            0x0302 => Self::SrcAlpha,
            0x0303 => Self::OneMinusSrcAlpha,
            0x0304 => Self::DstAlpha,
            0x0305 => Self::OneMinusDstAlpha,
            0x0306 => Self::DstColor,
            0x0307 => Self::OneMinusDstColor,
            0x0308 if allow_saturate => Self::SrcAlphaSaturate,
            0x8001 => Self::ConstantColor,
            0x8002 => Self::OneMinusConstantColor,
            0x8003 => Self::ConstantAlpha,
            0x8004 => Self::OneMinusConstantAlpha,
            _ => return Err(WebGlError::InvalidEnum),
        })
    }

    fn constant_color(self) -> bool {
        matches!(self, Self::ConstantColor | Self::OneMinusConstantColor)
    }

    fn constant_alpha(self) -> bool {
        matches!(self, Self::ConstantAlpha | Self::OneMinusConstantAlpha)
    }

    fn native(self, alpha: bool) -> NativeFactor {
        match self {
            Self::Zero => NativeFactor::Zero,
            Self::One => NativeFactor::One,
            Self::SrcColor if !alpha => NativeFactor::Src,
            Self::OneMinusSrcColor if !alpha => NativeFactor::OneMinusSrc,
            Self::SrcColor | Self::SrcAlpha => NativeFactor::SrcAlpha,
            Self::OneMinusSrcColor | Self::OneMinusSrcAlpha => NativeFactor::OneMinusSrcAlpha,
            Self::DstColor if !alpha => NativeFactor::Dst,
            Self::OneMinusDstColor if !alpha => NativeFactor::OneMinusDst,
            Self::DstColor | Self::DstAlpha => NativeFactor::DstAlpha,
            Self::OneMinusDstColor | Self::OneMinusDstAlpha => NativeFactor::OneMinusDstAlpha,
            Self::SrcAlphaSaturate if alpha => NativeFactor::One,
            Self::SrcAlphaSaturate => NativeFactor::SrcAlphaSaturated,
            Self::ConstantColor | Self::ConstantAlpha => NativeFactor::Constant,
            Self::OneMinusConstantColor | Self::OneMinusConstantAlpha => {
                NativeFactor::OneMinusConstant
            },
        }
    }
}

pub(super) struct BlendState {
    pub(super) enabled: bool,
    color: [f32; 4],
    equations: [Equation; 2],
    rgb: [Factor; 2],
    alpha: [Factor; 2],
}

impl Default for BlendState {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [0.0; 4],
            equations: [Equation::Add; 2],
            rgb: [Factor::One, Factor::Zero],
            alpha: [Factor::One, Factor::Zero],
        }
    }
}

impl BlendState {
    pub(super) fn set_factors(
        &mut self,
        rgb: [u32; 2],
        alpha: [u32; 2],
        profile: Profile,
    ) -> Result<(), WebGlError> {
        // GLES2 admits SRC_ALPHA_SATURATE only as a source factor; GLES3
        // admits it in all positions, with the alpha factor equal to one.
        let destination_saturate = profile == Profile::WebGl2;
        let [src_rgb, dst_rgb] = [
            Factor::parse(rgb[0], true)?,
            Factor::parse(rgb[1], destination_saturate)?,
        ];
        let alpha = [
            Factor::parse(alpha[0], true)?,
            Factor::parse(alpha[1], destination_saturate)?,
        ];
        if (src_rgb.constant_color() && dst_rgb.constant_alpha())
            || (src_rgb.constant_alpha() && dst_rgb.constant_color())
        {
            return Err(WebGlError::InvalidOperation);
        }
        self.rgb = [src_rgb, dst_rgb];
        self.alpha = alpha;
        Ok(())
    }

    pub(super) fn parameter(&self, pname: u32) -> Option<Reply> {
        Some(Reply::Int(match pname {
            0x8005 => return Some(Reply::Float4(self.color)),
            0x8009 => self.equations[0] as i64,
            0x883d => self.equations[1] as i64,
            0x80c8 => self.rgb[1] as i64,
            0x80c9 => self.rgb[0] as i64,
            0x80ca => self.alpha[1] as i64,
            0x80cb => self.alpha[0] as i64,
            _ => return None,
        }))
    }

    fn draw(&self, floating: bool) -> DrawBlend {
        let state = wgpu::BlendState {
            color: component(self.equations[0], self.rgb, false),
            alpha: component(self.equations[1], self.alpha, true),
        };
        let constant = (state.color.uses_constant() || state.alpha.uses_constant()).then(|| {
            let mut color = self.color;
            if !floating {
                color = color.map(clamp_color);
            }
            // RGB may use either the constant RGB channels or the constant
            // alpha scalar. Its two factors cannot require both simultaneously.
            if self.rgb.into_iter().any(Factor::constant_alpha) {
                color = [color[3]; 4];
            }
            let [r, g, b, a] = color.map(f64::from);
            wgpu::Color { r, g, b, a }
        });
        DrawBlend { state, constant }
    }
}

fn clamp_color(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

fn component(equation: Equation, [src, dst]: [Factor; 2], alpha: bool) -> wgpu::BlendComponent {
    let operation = match equation {
        Equation::Add => BlendOperation::Add,
        Equation::Subtract => BlendOperation::Subtract,
        Equation::ReverseSubtract => BlendOperation::ReverseSubtract,
        Equation::Min => BlendOperation::Min,
        Equation::Max => BlendOperation::Max,
    };
    // Native MIN/MAX must use ONE for both factors. GL keeps the factors
    // (and queries still expose them) for a later return to arithmetic.
    let (src_factor, dst_factor) = match equation {
        Equation::Min | Equation::Max => (NativeFactor::One, NativeFactor::One),
        _ => (src.native(alpha), dst.native(alpha)),
    };
    wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation,
    }
}

#[derive(Clone, Copy)]
pub(super) struct DrawBlend {
    pub(super) state: wgpu::BlendState,
    pub(super) constant: Option<wgpu::Color>,
}

impl WebGlContext {
    pub(super) fn blend_command(&mut self, command: BlendCommand) -> Result<(), WebGlError> {
        match command {
            BlendCommand::Color(color) => {
                self.blend.color = if self.profile == Profile::WebGl1 {
                    color.map(clamp_color)
                } else {
                    color
                };
            },
            BlendCommand::Equation { rgb, alpha } => {
                let minmax = self.profile == Profile::WebGl2
                    || self.extensions.has(extensions::BLEND_MINMAX);
                self.blend.equations = [
                    Equation::parse(rgb, minmax)?,
                    Equation::parse(alpha, minmax)?,
                ];
            },
            BlendCommand::Factors {
                src_rgb,
                dst_rgb,
                src_alpha,
                dst_alpha,
            } => {
                self.blend
                    .set_factors([src_rgb, dst_rgb], [src_alpha, dst_alpha], self.profile)?;
            },
        }
        Ok(())
    }

    pub(super) fn draw_blend(
        &self,
        target_format: Option<TextureFormat>,
        integer_color: bool,
    ) -> Result<Option<DrawBlend>, WebGlError> {
        let Some(format) = target_format.filter(|_| self.blend.enabled && !integer_color) else {
            return Ok(None);
        };
        use TextureFormat as F;
        if !format
            .guaranteed_format_features(self.canvas.device.features())
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
            || (matches!(format, F::R32Float | F::Rg32Float | F::Rgba32Float)
                && !self.extensions.has(extensions::FLOAT_BLEND))
        {
            return Err(WebGlError::InvalidOperation);
        }
        let floating = matches!(
            format,
            F::R16Float
                | F::Rg16Float
                | F::Rgba16Float
                | F::R32Float
                | F::Rg32Float
                | F::Rgba32Float
                | F::Rg11b10Ufloat
                | F::Rgb9e5Ufloat
        );
        Ok(Some(self.blend.draw(floating)))
    }
}
