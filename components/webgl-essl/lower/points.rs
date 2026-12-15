// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Raster-only adapter. The capture lowering continues to run the original
//! vertex shader once per GL vertex, in unmodified ESSL clip coordinates.

use super::{
    Builder, Ctx, Decoration, HashMap, InputBinding, LoweringError, Operand, OutputBinding,
    StorageClass, TypeKind, Word, int_constant,
};

pub const CORNERS: u32 = 6;

/// This varying follows all user outputs, including unconsumed matrix
/// columns. It is neither a GL varying nor a transform feedback slot.
pub(crate) fn coord_location(
    fragment: &crate::ast::TranslationUnit,
    vertex: &crate::reflect::ProgramReflection,
) -> Option<u32> {
    super::uses_input(fragment, "gl_PointCoord").then(|| {
        vertex
            .outputs
            .iter()
            .map(|o| {
                o.location + crate::reflect::location_span_for(o.kind) * o.array_length.unwrap_or(1)
            })
            .max()
            .unwrap_or(0)
    })
}

/// Pipeline state, not GL uniforms. Zero defaults keep non-point draws
/// unchanged, even when the same program writes gl_PointSize.
pub fn constants([width, height]: [u32; 2], direct: bool, limit: u32) -> [(&'static str, f64); 4] {
    [
        ("4", 1.0 / f64::from(width.max(1))),
        ("5", 1.0 / f64::from(height.max(1))),
        ("6", f64::from(u32::from(direct))),
        ("7", f64::from(limit)),
    ]
}

#[derive(Clone, Copy)]
pub(super) struct Raster {
    width: Word,
    height: Word,
    direct: Word,
    limit: Word,
    coord: Option<Word>,
}

fn varying(b: &mut Builder, storage: StorageClass, ty: Word, location: u32) -> Word {
    let ptr = b.type_pointer(None, storage, ty);
    let var = b.variable(ptr, None, storage, None);
    b.decorate(var, Decoration::Location, [Operand::LiteralBit32(location)]);
    var
}

pub(super) fn input(b: &mut Builder, location: u32, ty: Word) -> InputBinding {
    InputBinding {
        vars: vec![varying(b, StorageClass::Input, ty, location)],
        array: None,
        pointee_type: ty,
        kind: TypeKind::Vec2,
        storage: StorageClass::Input,
    }
}

impl Raster {
    pub(super) fn new(
        b: &mut Builder,
        outputs: &mut HashMap<String, OutputBinding>,
        location: Option<u32>,
        float: Word,
        vec2: Word,
    ) -> Self {
        let coord = location.map(|location| {
            let var = varying(b, StorageClass::Output, vec2, location);
            outputs.insert(
                "$point_coord".into(),
                OutputBinding {
                    vars: vec![var],
                    array: None,
                    kind: TypeKind::Vec2,
                    storage: StorageClass::Output,
                },
            );
            var
        });
        let mut constant = |id, name: &str| {
            let value = b.spec_constant_bit32(float, 0);
            b.name(value, name);
            b.decorate(value, Decoration::SpecId, [Operand::LiteralBit32(id)]);
            value
        };
        Self {
            width: constant(4, "point_inv_width"),
            height: constant(5, "point_inv_height"),
            direct: constant(6, "point_direct"),
            limit: constant(7, "point_limit"),
            coord,
        }
    }

    /// Ordinary arrays use a hardware instance per point. Indexed and
    /// instanced GL calls retain the GL instance and expand the vertex stream.
    pub(super) fn logical_id(
        self,
        ctx: &mut Ctx,
        name: &str,
        value: Word,
    ) -> Result<Word, LoweringError> {
        let i = ctx.type_int;
        let zero = ctx.b.constant_bit32(ctx.type_float, 0);
        let zero_i = int_constant(ctx, 0);
        let six = int_constant(ctx, CORNERS as i32);
        (|| {
            let direct = ctx
                .b
                .f_ord_greater_than(ctx.type_bool, None, self.direct, zero)?;
            if name == "gl_InstanceID" {
                return ctx.b.select(i, None, direct, zero_i, value);
            }
            let active = ctx
                .b
                .f_ord_greater_than(ctx.type_bool, None, self.width, zero)?;
            let instance = ctx
                .b
                .load(i, None, ctx.inputs["gl_InstanceID"].vars[0], None, [])?;
            let index = ctx.b.s_div(i, None, value, six)?;
            let point = ctx.b.select(i, None, direct, instance, index)?;
            ctx.b.select(i, None, active, point, value)
        })()
        .map_err(build_error)
    }
}

pub(super) fn finish(ctx: &mut Ctx) -> Result<(), LoweringError> {
    let Some(raster) = ctx.points else {
        return Ok(());
    };
    expand(ctx, raster).map_err(build_error)
}

fn expand(ctx: &mut Ctx, raster: Raster) -> Result<(), rspirv::dr::Error> {
    let i = ctx.type_int;
    let f = ctx.type_float;
    let [two, three, six] = [2, 3, CORNERS as i32].map(|v| int_constant(ctx, v));
    let b = &mut ctx.b;
    let zero = b.constant_bit32(f, 0);
    let one = b.constant_bit32(f, 1.0f32.to_bits());
    let active = b.f_ord_greater_than(ctx.type_bool, None, raster.width, zero)?;
    let id = b.load(i, None, ctx.inputs["gl_VertexID"].vars[0], None, [])?;
    // Two CCW triangles: TL, BL, TR and BR, TR, BL. Point coordinates
    // have an upper-left origin, regardless of the backing image row order.
    let at = b.s_mod(i, None, id, six)?;
    let k = b.s_mod(i, None, at, three)?;
    let second = b.s_greater_than_equal(ctx.type_bool, None, at, three)?;
    let reverse = b.i_sub(i, None, three, k)?;
    let corner = b.select(i, None, second, reverse, k)?;
    let right = b.s_div(i, None, corner, two)?;
    let bottom = b.s_mod(i, None, corner, two)?;
    let u = b.convert_s_to_f(f, None, right)?;
    let v = b.convert_s_to_f(f, None, bottom)?;
    if let Some(coord) = raster.coord {
        let uv = b.composite_construct(ctx.type_vec2, None, [u, v])?;
        b.store(coord, uv, None, [])?;
    }
    let pos = ctx.outputs["gl_Position"].vars[0];
    let p = b.load(ctx.type_vec4, None, pos, None, [])?;
    let x = b.composite_extract(f, None, p, [0])?;
    let y = b.composite_extract(f, None, p, [1])?;
    let z = b.composite_extract(f, None, p, [2])?;
    let w = b.composite_extract(f, None, p, [3])?;
    let size = b.load(f, None, ctx.outputs["gl_PointSize"].vars[0], None, [])?;
    let positive = b.f_ord_greater_than(ctx.type_bool, None, size, one)?;
    let size = b.select(f, None, positive, size, one)?;
    let too_big = b.f_ord_greater_than(ctx.type_bool, None, size, raster.limit)?;
    let size = b.select(f, None, too_big, raster.limit, size)?;
    // Expand before clipping, preserving z and w. The final image-row
    // transform and clip-depth remapping run after this adapter.
    let mut shift = |value, coord, scale, invert| {
        let twice = b.f_add(f, None, coord, coord)?;
        let axis = if invert {
            b.f_sub(f, None, one, twice)?
        } else {
            b.f_sub(f, None, twice, one)?
        };
        let extent = b.f_mul(f, None, size, scale)?;
        let half = b.f_mul(f, None, extent, w)?;
        let delta = b.f_mul(f, None, axis, half)?;
        let moved = b.f_add(f, None, value, delta)?;
        b.select(f, None, active, moved, value)
    };
    let x = shift(x, u, raster.width, false)?;
    let y = shift(y, v, raster.height, true)?;
    let expanded = b.composite_construct(ctx.type_vec4, None, [x, y, z, w])?;
    b.store(pos, expanded, None, [])
}

fn build_error(error: rspirv::dr::Error) -> LoweringError {
    LoweringError::SpirvBuild(format!("{error:?}"))
}
