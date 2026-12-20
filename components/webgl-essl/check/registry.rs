use std::collections::HashMap;

use crate::ast::{SamplerClass, SamplerDimension, TypeKind};

#[derive(Debug, Clone, PartialEq)]
pub struct Signature {
    pub params: Vec<TypeKind>,
    pub result: TypeKind,
}

impl Signature {
    pub fn matches(&self, args: &[TypeKind]) -> bool {
        self.params.len() == args.len() && self.params.iter().zip(args).all(|(p, a)| p == a)
    }
}

#[derive(Debug, Default)]
pub struct Registry {
    signatures: HashMap<String, Vec<Signature>>,
}

impl Registry {
    pub fn with_builtins(version: u32) -> Self {
        let mut r = Self::default();
        populate(&mut r, version);
        r
    }

    pub(super) fn register_texture_lod_ext(&mut self) {
        use TypeKind::*;
        for (sampler, coord, grad, stem) in [
            (Sampler2D, Vec2, Vec2, "texture2D"),
            (Sampler2D, Vec3, Vec2, "texture2DProj"),
            (Sampler2D, Vec4, Vec2, "texture2DProj"),
            (SamplerCube, Vec3, Vec3, "textureCube"),
        ] {
            self.register(&format!("{stem}LodEXT"), vec![sampler, coord, Float], Vec4);
            self.register(
                &format!("{stem}GradEXT"),
                vec![sampler, coord, grad, grad],
                Vec4,
            );
        }
    }

    pub(super) fn register_derivatives(&mut self) {
        use TypeKind::*;
        for name in crate::ast::DERIVATIVES {
            for kind in [Float, Vec2, Vec3, Vec4] {
                self.register(name, vec![kind], kind);
            }
        }
    }

    pub fn register(&mut self, name: &str, params: Vec<TypeKind>, result: TypeKind) {
        self.signatures
            .entry(name.to_string())
            .or_default()
            .push(Signature { params, result });
    }

    pub fn lookup(&self, name: &str, args: &[TypeKind]) -> LookupOutcome<'_> {
        match self.signatures.get(name) {
            Some(sigs) => match sigs.iter().find(|s| s.matches(args)) {
                Some(sig) => LookupOutcome::Match(sig),
                None => LookupOutcome::Mismatch(sigs.as_slice()),
            },
            None => LookupOutcome::Unknown,
        }
    }
}

#[derive(Debug)]
pub enum LookupOutcome<'a> {
    Match(&'a Signature),
    Mismatch(&'a [Signature]),
    Unknown,
}

fn populate(r: &mut Registry, version: u32) {
    use TypeKind::*;
    let vec_t: &[TypeKind] = &[Float, Vec2, Vec3, Vec4];

    for name in [
        "radians", "degrees", "sin", "cos", "tan", "asin", "acos", "atan",
    ] {
        for &t in vec_t {
            r.register(name, vec![t], t);
        }
    }
    for &t in vec_t {
        r.register("atan", vec![t, t], t);
    }

    for name in ["exp", "log", "exp2", "log2", "sqrt", "inversesqrt"] {
        for &t in vec_t {
            r.register(name, vec![t], t);
        }
    }
    for &t in vec_t {
        r.register("pow", vec![t, t], t);
    }

    for name in ["abs", "sign", "floor", "ceil", "fract"] {
        for &t in vec_t {
            r.register(name, vec![t], t);
        }
    }
    for name in ["mod", "min", "max"] {
        for &t in vec_t {
            r.register(name, vec![t, t], t);
            if t != Float {
                r.register(name, vec![t, Float], t);
            }
        }
    }
    for &t in vec_t {
        r.register("clamp", vec![t, t, t], t);
        if t != Float {
            r.register("clamp", vec![t, Float, Float], t);
        }
        r.register("mix", vec![t, t, t], t);
        if t != Float {
            r.register("mix", vec![t, t, Float], t);
        }
        r.register("step", vec![t, t], t);
        if t != Float {
            r.register("step", vec![Float, t], t);
        }
        r.register("smoothstep", vec![t, t, t], t);
        if t != Float {
            r.register("smoothstep", vec![Float, Float, t], t);
        }
    }

    for &t in vec_t {
        r.register("length", vec![t], Float);
        r.register("distance", vec![t, t], Float);
        r.register("dot", vec![t, t], Float);
        r.register("normalize", vec![t], t);
        r.register("faceforward", vec![t, t, t], t);
        r.register("reflect", vec![t, t], t);
        r.register("refract", vec![t, t, Float], t);
    }
    r.register("cross", vec![Vec3, Vec3], Vec3);

    for columns in 2..=4 {
        for rows in 2..=4 {
            let matrix = TypeKind::matrix_kind(columns, rows).expect("matrix dimensions");
            if version >= 300 || columns == rows {
                r.register("matrixCompMult", vec![matrix, matrix], matrix);
            }
            if version >= 300 {
                let transpose = TypeKind::matrix_kind(rows, columns).expect("matrix dimensions");
                r.register("transpose", vec![matrix], transpose);
                if rows == columns {
                    r.register("inverse", vec![matrix], matrix);
                }
                let column = TypeKind::float_vector(rows).expect("matrix column type");
                let row = TypeKind::float_vector(columns).expect("matrix row type");
                r.register("outerProduct", vec![column, row], matrix);
            }
        }
    }

    let vec_to_bvec = [
        (Vec2, Bvec2),
        (Vec3, Bvec3),
        (Vec4, Bvec4),
        (Ivec2, Bvec2),
        (Ivec3, Bvec3),
        (Ivec4, Bvec4),
    ];
    for &(v, bv) in &vec_to_bvec {
        for name in [
            "lessThan",
            "lessThanEqual",
            "greaterThan",
            "greaterThanEqual",
            "equal",
            "notEqual",
        ] {
            r.register(name, vec![v, v], bv);
        }
    }
    for bv in [Bvec2, Bvec3, Bvec4] {
        r.register("equal", vec![bv, bv], bv);
        r.register("notEqual", vec![bv, bv], bv);
        r.register("any", vec![bv], Bool);
        r.register("all", vec![bv], Bool);
        r.register("not", vec![bv], bv);
    }

    if version < 300 {
        for (sample, level, sampler, coordinate) in [
            ("texture2D", "texture2DLod", Sampler2D, Vec2),
            ("textureCube", "textureCubeLod", SamplerCube, Vec3),
            ("texture2DProj", "texture2DProjLod", Sampler2D, Vec3),
            ("texture2DProj", "texture2DProjLod", Sampler2D, Vec4),
        ] {
            r.register(sample, vec![sampler, coordinate], Vec4);
            r.register(sample, vec![sampler, coordinate, Float], Vec4);
            r.register(level, vec![sampler, coordinate, Float], Vec4);
        }
    } else {
        register_typed_textures(r);
    }
}

fn register_typed_textures(r: &mut Registry) {
    use SamplerDimension::{Cube, D2, D2Array, D3};
    use TypeKind::*;
    for kind in [
        Sampler2D,
        SamplerCube,
        Sampler3D,
        Sampler2DArray,
        ISampler2D,
        ISamplerCube,
        ISampler3D,
        ISampler2DArray,
        USampler2D,
        USamplerCube,
        USampler3D,
        USampler2DArray,
        Sampler2DShadow,
        SamplerCubeShadow,
        Sampler2DArrayShadow,
    ] {
        let sampler = kind.sampler_type().expect("sampler overload kind");
        let result = sampler.result_kind();
        let coord = sampler.sample_coordinate();
        let shadow = sampler.class == SamplerClass::Depth;
        r.register("textureSize", vec![kind, Int], sampler.size_kind());
        r.register("texture", vec![kind, coord], result);
        if !shadow || sampler.dimension != D2Array {
            r.register("texture", vec![kind, coord, Float], result);
        }
        if !shadow || sampler.dimension == D2 {
            r.register("textureLod", vec![kind, coord, Float], result);
        }
        let grad = match sampler.dimension {
            D2 | D2Array => Vec2,
            Cube | D3 => Vec3,
        };
        r.register("textureGrad", vec![kind, coord, grad, grad], result);
        if sampler.supports_fetch() {
            r.register("texelFetch", vec![kind, sampler.size_kind(), Int], result);
            let offset = if sampler.dimension == D3 {
                Ivec3
            } else {
                Ivec2
            };
            r.register(
                "texelFetchOffset",
                vec![kind, sampler.size_kind(), Int, offset],
                result,
            );
        }
        let projected: &[TypeKind] = match (sampler.dimension, shadow) {
            (D2, false) => &[Vec3, Vec4],
            (D2, true) | (D3, false) => &[Vec4],
            _ => &[],
        };
        for &projected_coord in projected {
            r.register("textureProj", vec![kind, projected_coord], result);
            r.register("textureProj", vec![kind, projected_coord, Float], result);
            r.register("textureProjLod", vec![kind, projected_coord, Float], result);
            r.register(
                "textureProjGrad",
                vec![kind, projected_coord, grad, grad],
                result,
            );
        }
    }
}
