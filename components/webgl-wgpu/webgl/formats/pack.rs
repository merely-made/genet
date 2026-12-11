// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;

impl FormatRow {
    pub(super) fn pack_pixel(self, pixel: &[u8], out: &mut Vec<u8>) {
        match self.packing {
            Copy => out.extend_from_slice(pixel),
            ExpandRgb {
                component_bytes,
                one,
            } => {
                out.extend_from_slice(pixel);
                match component_bytes {
                    1 => out.push(one as u8),
                    2 => out.extend_from_slice(&(one as u16).to_ne_bytes()),
                    4 => out.extend_from_slice(&one.to_ne_bytes()),
                    _ => unreachable!("RGB expansion uses one, two or four bytes per component"),
                }
            },
            FloatToHalf { channels } => {
                for channel in pixel.chunks_exact(4) {
                    let value =
                        f32::from_ne_bytes(channel.try_into().expect("four bytes per float"));
                    out.extend_from_slice(&(float_bits(value, 10, true) as u16).to_ne_bytes());
                }
                if channels == 3 {
                    out.extend_from_slice(&0x3c00u16.to_ne_bytes());
                }
            },
            LegacyFloat => {
                let half_one = 0x3c00u16.to_ne_bytes();
                let float_one = 1.0f32.to_ne_bytes();
                let one: &[u8] = if self.ty == HALF_FLOAT_OES {
                    &half_one
                } else {
                    &float_one
                };
                let component = one.len();
                let zero = [0; 4];
                let luma = &pixel[..component];
                let channels = match self.external {
                    ALPHA => [&zero[..component], &zero[..component], &zero[..component], luma],
                    LUMINANCE => [luma, luma, luma, one],
                    LUMINANCE_ALPHA => [luma, luma, luma, &pixel[component..]],
                    _ => unreachable!("legacy single- and dual-channel float formats"),
                };
                for channel in channels {
                    out.extend_from_slice(channel);
                }
            },
            PackedFloat { shared_exponent } => {
                let mut rgb = [0.0; 3];
                if self.ty == HALF_FLOAT {
                    for (out, channel) in rgb.iter_mut().zip(pixel.chunks_exact(2)) {
                        *out = half_to_float(u16::from_ne_bytes([channel[0], channel[1]]));
                    }
                } else {
                    for (out, channel) in rgb.iter_mut().zip(pixel.chunks_exact(4)) {
                        *out =
                            f32::from_ne_bytes(channel.try_into().expect("four bytes per float"));
                    }
                }
                let packed = if shared_exponent {
                    rgb9e5(rgb)
                } else {
                    float_bits(rgb[0], 6, false)
                        | float_bits(rgb[1], 6, false) << 11
                        | float_bits(rgb[2], 5, false) << 22
                };
                out.extend_from_slice(&packed.to_ne_bytes());
            },
            Rgb5A1From1010102 => {
                let word =
                    u32::from_ne_bytes(pixel.try_into().expect("four bytes per packed pixel"));
                let channels = [
                    (word & 1023) as u16,
                    ((word >> 10) & 1023) as u16,
                    ((word >> 20) & 1023) as u16,
                ];
                let rgb = channels.map(|v| ((u32::from(v) * 31 + 511) / 1023) as u16);
                out.extend_from_slice(&[
                    to_byte(rgb[0], 31),
                    to_byte(rgb[1], 31),
                    to_byte(rgb[2], 31),
                    if word >> 30 >= 2 { 255 } else { 0 },
                ]);
            },
            _ => out.extend_from_slice(&self.rgba8(pixel)),
        }
    }

    pub(in crate::webgl) fn pack_dom_pixel(
        self,
        rgba: [u8; 4],
        out: &mut Vec<u8>,
    ) -> Result<(), WebGlError> {
        let [r, g, b, a] = rgba;
        let mut pixel = [0u8; 16];
        let selected: &[u8] = match self.external {
            ALPHA => &[a],
            LUMINANCE | RED | 0x8d94 => &[r],
            LUMINANCE_ALPHA => &[r, a],
            RG | 0x8228 => &[r, g],
            RGB | 0x8d98 => &[r, g, b],
            RGBA | 0x8d99 => &rgba,
            _ => return Err(WebGlError::InvalidOperation),
        };
        match self.ty {
            UBYTE => pixel[..selected.len()].copy_from_slice(selected),
            FLOAT => {
                for (src, dst) in selected.iter().zip(pixel.chunks_exact_mut(4)) {
                    dst.copy_from_slice(&(f32::from(*src) / 255.0).to_ne_bytes());
                }
            },
            HALF_FLOAT | HALF_FLOAT_OES => {
                for (src, dst) in selected.iter().zip(pixel.chunks_exact_mut(2)) {
                    let half = float_bits(f32::from(*src) / 255.0, 10, true) as u16;
                    dst.copy_from_slice(&half.to_ne_bytes());
                }
            },
            RGB_565 | RGBA_4444 | RGBA_5551 => {
                let bits = match self.ty {
                    RGB_565 => [5, 6, 5, 0],
                    RGBA_4444 => [4, 4, 4, 4],
                    _ => [5, 5, 5, 1],
                };
                let mut word = 0u16;
                for (&component, bits) in selected.iter().zip(bits) {
                    word = (word << bits) | quantize(component, bits) as u16;
                }
                pixel[..2].copy_from_slice(&word.to_ne_bytes());
            },
            UINT_2_10_10_10 if self.external == RGBA => {
                let word = quantize(r, 10)
                    | (quantize(g, 10) << 10)
                    | (quantize(b, 10) << 20)
                    | (quantize(a, 2) << 30);
                pixel[..4].copy_from_slice(&word.to_ne_bytes());
            },
            UINT_10F_11F_11F | UINT_5_9_9_9 => {
                let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.0);
                let word = if self.ty == UINT_5_9_9_9 {
                    rgb9e5([r, g, b])
                } else {
                    float_bits(r, 6, false)
                        | float_bits(g, 6, false) << 11
                        | float_bits(b, 5, false) << 22
                };
                pixel[..4].copy_from_slice(&word.to_ne_bytes());
            },
            _ => return Err(WebGlError::InvalidOperation),
        }
        self.pack_pixel(&pixel[..self.source_bytes_per_pixel as usize], out);
        Ok(())
    }

    pub(super) fn premultiply_unpacked_float(self, bytes: &mut [u8]) {
        if self.ty == FLOAT {
            for pixel in bytes.chunks_exact_mut(16) {
                let alpha = f32::from_ne_bytes(pixel[12..].try_into().expect("four alpha bytes"));
                for component in pixel[..12].chunks_exact_mut(4) {
                    let value = f32::from_ne_bytes((*component).try_into().expect("four color bytes"));
                    component.copy_from_slice(&(value * alpha).to_ne_bytes());
                }
            }
        } else {
            for pixel in bytes.chunks_exact_mut(8) {
                let alpha = half_to_float(u16::from_ne_bytes([pixel[6], pixel[7]]));
                for component in pixel[..6].chunks_exact_mut(2) {
                    let value = half_to_float(u16::from_ne_bytes([component[0], component[1]]));
                    let half = float_bits(value * alpha, 10, true) as u16;
                    component.copy_from_slice(&half.to_ne_bytes());
                }
            }
        }
    }
}

fn quantize(value: u8, bits: u32) -> u32 {
    (u32::from(value) * ((1 << bits) - 1) + 127) / 255
}

/// A binary float with a five-bit exponent; f16 has a sign, R11/G11/B10 do not.
fn float_bits(value: f32, mantissa: u32, signed: bool) -> u32 {
    let raw = value.to_bits();
    let sign = if signed {
        (raw >> 31) << (5 + mantissa)
    } else {
        0
    };
    if !signed && value < 0.0 {
        return 0;
    }
    let exponent = (raw >> 23 & 0xff) as i32;
    let fraction = raw & 0x7fffff;
    if exponent == 255 {
        return sign | 31 << mantissa | u32::from(fraction != 0) << (mantissa - 1);
    }
    let target_exponent = exponent - 127 + 15;
    if target_exponent <= 0 {
        let scaled = value.abs() * 2.0f32.powi(14 + mantissa as i32);
        return sign | scaled.round_ties_even() as u32;
    }
    if target_exponent >= 31 {
        return sign | 31 << mantissa;
    }
    let shift = 23 - mantissa;
    let rounded = (fraction + (1 << (shift - 1)) - 1 + ((fraction >> shift) & 1)) >> shift;
    sign | (((target_exponent as u32) << mantissa) + rounded)
}

pub(in crate::webgl) fn half_to_float(raw: u16) -> f32 {
    let sign = u32::from(raw & 0x8000) << 16;
    let exponent = u32::from(raw >> 10 & 0x1f);
    let fraction = u32::from(raw & 0x3ff);
    if exponent == 0 {
        f32::from_bits(sign) + f32::from_bits(sign | 0x33800000) * fraction as f32
    } else {
        let exponent = if exponent == 31 { 255 } else { exponent + 112 };
        f32::from_bits(sign | exponent << 23 | fraction << 13)
    }
}

fn rgb9e5(rgb: [f32; 3]) -> u32 {
    let rgb = rgb.map(|v| {
        if v.is_nan() {
            0.0
        } else {
            v.clamp(0.0, 65408.0)
        }
    });
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let mut exponent = if max == 0.0 {
        0
    } else {
        (((max.to_bits() >> 23) as i32) - 111).max(0)
    };
    let scale = 2.0f32.powi(24 - exponent);
    if (max * scale).round() >= 512.0 {
        exponent += 1;
    }
    let scale = 2.0f32.powi(24 - exponent);
    let [r, g, b] = rgb.map(|v| (v * scale).round() as u32);
    r | (g << 9) | (b << 18) | ((exponent as u32) << 27)
}
