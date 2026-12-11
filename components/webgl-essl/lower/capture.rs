/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Reuse the linked vertex program as an ordinary function, with the
//! pre-rasterization ESSL values represented as typed inputs and outputs.

use std::collections::HashSet;

use naga::{
    Binding, BuiltIn, Expression, Function, Handle, Module, ScalarKind, Span, Type, TypeInner,
};
use rspirv::binary::Assemble;

use crate::PreparedShader;
use crate::ast::TypeKind;
use crate::constructors::ConstructorShape;
use crate::reflect::{self, LinkedProgramPlan};
use crate::validate::ShaderStage;

use super::{CaptureLocations, LoweringError, build_spirv};

pub(super) struct CaptureBody {
    pub(super) module: Module,
    pub(super) vertex: Handle<Function>,
    pub(super) inputs: Vec<CaptureInput>,
    pub(super) arguments: Vec<Argument>,
    pub(super) input_stride_words: u32,
    pub(super) outputs: Vec<CaptureOutput>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct CaptureInput {
    pub(super) name: String,
    pub(super) kind: TypeKind,
    pub(super) location: u32,
    pub(super) word_offset: u32,
    pub(super) word_count: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Argument {
    pub(super) word_offset: u32,
    pub(super) element: ScalarKind,
    pub(super) word_count: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct CaptureOutput {
    pub(super) name: String,
    pub(super) kind: TypeKind,
    pub(super) size: u32,
    /// The ordinary function returns one field per array element and matrix column.
    pub(super) return_members: Vec<u32>,
    pub(super) word_count: u32,
}

pub(super) fn build_capture_body(
    shader: &PreparedShader,
    linked: &LinkedProgramPlan,
    varying_names: &[String],
) -> Result<CaptureBody, LoweringError> {
    let reflection = reflect::reflect(&shader.tu, ShaderStage::Vertex);
    let mut shader_outputs = reflection.outputs;
    let position = shader_outputs
        .iter()
        .map(|output| {
            output.location + location_count(output.kind) * output.array_length.unwrap_or(1)
        })
        .max()
        .unwrap_or(0);
    let point_size = position + 1;
    shader_outputs.extend([
        reflect::OutputBinding {
            array_length: None,
            name: "gl_Position".into(),
            kind: TypeKind::Vec4,
            location: position,
        },
        reflect::OutputBinding {
            array_length: None,
            name: "gl_PointSize".into(),
            kind: TypeKind::Float,
            location: point_size,
        },
    ]);

    let mut locations = HashSet::new();
    let requested = varying_names
        .iter()
        .map(|name| {
            let output = select_output(&shader_outputs, name)?;
            if !output
                .locations
                .clone()
                .all(|location| locations.insert(location))
            {
                return Err(shape(format!(
                    "duplicate transform feedback varying {name:?}"
                )));
            }
            Ok(output)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let spirv = build_spirv(
        &shader.tu,
        ShaderStage::Vertex,
        (&shader.types, &shader.functions),
        Some(linked),
        Some(CaptureLocations {
            position,
            point_size,
        }),
        super::FragmentDepth::Unused,
        shader.constants,
    )?;
    let words = spirv.assemble();
    let bytes: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let options = naga::front::spv::Options {
        adjust_coordinate_space: false,
        ..Default::default()
    };
    let mut module = naga::front::spv::parse_u8_slice(&bytes, &options)
        .map_err(|err| LoweringError::NagaParse(format!("{err:?}")))?;
    super::texture::complete_array_size_helpers(&mut module);
    let mut function = module
        .entry_points
        .pop()
        .ok_or_else(|| shape("capture vertex has no entry point"))?
        .function;

    let mut input_stride_words = 2;
    let mut inputs = Vec::new();
    for input in reflection.inputs {
        let count = word_count(input.kind)?;
        inputs.push(CaptureInput {
            name: input.name,
            kind: input.kind,
            location: input.location,
            word_offset: input_stride_words,
            word_count: count,
        });
        input_stride_words += count;
    }
    let arguments = function
        .arguments
        .iter_mut()
        .map(|param| {
            let (offset, expected) = match param.binding.take() {
                Some(Binding::BuiltIn(BuiltIn::VertexIndex)) => (0, (ScalarKind::Uint, 1)),
                Some(Binding::BuiltIn(BuiltIn::InstanceIndex)) => (1, (ScalarKind::Uint, 1)),
                Some(Binding::Location { location, .. }) => {
                    let field = inputs
                        .iter()
                        .find(|field| {
                            (field.location..field.location + location_count(field.kind))
                                .contains(&location)
                        })
                        .ok_or_else(|| shape(format!("unmapped vertex location {location}")))?;
                    let column_width = field.word_count / location_count(field.kind);
                    (
                        field.word_offset + (location - field.location) * column_width,
                        (scalar_kind(field.kind), column_width),
                    )
                },
                _ => return Err(shape("unsupported vertex capture input binding")),
            };
            let (element, word_count) = io_words(&module.types[param.ty].inner)
                .filter(|&actual| actual == expected)
                .ok_or_else(|| {
                    shape(format!(
                        "vertex word layout disagrees with input at offset {offset}"
                    ))
                })?;
            Ok(Argument {
                word_offset: offset,
                element,
                word_count,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let result = function
        .result
        .as_mut()
        .ok_or_else(|| shape("capture vertex has no outputs"))?;
    let original_ty = result.ty;
    let TypeInner::Struct { mut members, span } = module.types[original_ty].inner.clone() else {
        return Err(shape("capture vertex did not return its output structure"));
    };

    let outputs = requested.into_iter().map(|output| {
        let columns = location_count(output.kind);
        let size = word_count(output.kind)?;
        let expected = (scalar_kind(output.kind), size / columns);
        let return_members = output.locations.map(|location| {
            let (index, member) = members.iter().enumerate().find(|(_, member)| {
                matches!(member.binding, Some(Binding::Location { location: actual, .. }) if actual == location)
            }).ok_or_else(|| shape(format!("unmapped capture output `{}`", output.name)))?;
            if io_words(&module.types[member.ty].inner) != Some(expected) {
                return Err(shape(format!("capture output `{}` does not match its declared type", output.name)));
            }
            Ok(index as u32)
        }).collect::<Result<Vec<_>, _>>()?;
        Ok(CaptureOutput {
            name: output.name.to_owned(),
            kind: output.kind,
            size: output.size,
            return_members,
            word_count: size * output.size,
        })
    }).collect::<Result<Vec<_>, _>>()?;

    for member in &mut members {
        member.binding = None;
    }
    let output_ty = module.types.insert(
        Type {
            name: Some("EsslCaptureOutputs".into()),
            inner: TypeInner::Struct { members, span },
        },
        Span::UNDEFINED,
    );
    result.ty = output_ty;
    result.binding = None;
    for (_, expression) in function.expressions.iter_mut() {
        if let Expression::Compose { ty, .. } = expression
            && *ty == original_ty
        {
            *ty = output_ty;
        }
    }

    function.name = Some("essl_capture_vertex".into());
    let vertex = module.functions.append(function, Span::UNDEFINED);
    Ok(CaptureBody {
        module,
        vertex,
        inputs,
        arguments,
        input_stride_words,
        outputs,
    })
}

struct SelectedOutput<'a> {
    name: &'a str,
    kind: TypeKind,
    size: u32,
    locations: std::ops::Range<u32>,
}

fn select_output<'a>(
    outputs: &[reflect::OutputBinding],
    name: &'a str,
) -> Result<SelectedOutput<'a>, LoweringError> {
    let unknown = || shape(format!("unknown transform feedback varying {name:?}"));
    let (base, element) = if let Some((base, suffix)) = name.split_once('[') {
        let index = suffix.strip_suffix(']').ok_or_else(unknown)?;
        if index.is_empty()
            || !index.bytes().all(|byte| byte.is_ascii_digit())
            || (index.len() > 1 && index.starts_with('0'))
        {
            return Err(unknown());
        }
        (base, Some(index.parse::<u32>().map_err(|_| unknown())?))
    } else {
        (name, None)
    };
    let output = outputs
        .iter()
        .find(|output| output.name == base)
        .ok_or_else(unknown)?;
    let columns = location_count(output.kind);
    let (start, size) = if let Some(index) = element {
        if !output.array_length.is_some_and(|length| index < length) {
            return Err(unknown());
        }
        (output.location + columns * index, 1)
    } else {
        (output.location, output.array_length.unwrap_or(1))
    };
    Ok(SelectedOutput {
        name,
        kind: output.kind,
        size,
        locations: start..start + columns * size,
    })
}

fn location_count(kind: TypeKind) -> u32 {
    match ConstructorShape::of(kind) {
        Some(ConstructorShape::Matrix { columns, .. }) => columns,
        _ => 1,
    }
}

fn word_count(kind: TypeKind) -> Result<u32, LoweringError> {
    let shape = ConstructorShape::of(kind)
        .filter(|shape| shape.element() != TypeKind::Bool)
        .ok_or_else(|| shape(format!("unsupported capture type {kind:?}")))?;
    Ok(shape.components())
}

fn scalar_kind(kind: TypeKind) -> ScalarKind {
    match ConstructorShape::of(kind).map(ConstructorShape::element) {
        Some(TypeKind::Int) => ScalarKind::Sint,
        Some(TypeKind::Uint) => ScalarKind::Uint,
        Some(TypeKind::Float) => ScalarKind::Float,
        _ => unreachable!("capture shapes check supported scalar kinds"),
    }
}

fn io_words(ty: &TypeInner) -> Option<(ScalarKind, u32)> {
    let (scalar, size) = match *ty {
        TypeInner::Scalar(scalar) => (scalar, 1),
        TypeInner::Vector { size, scalar } => (scalar, size as u32),
        _ => return None,
    };
    (scalar.width == 4).then_some((scalar.kind, size))
}

fn shape(what: impl Into<String>) -> LoweringError {
    LoweringError::UnsupportedShape { what: what.into() }
}

#[cfg(test)]
mod tests {
    use naga::{EntryPoint, Statement};

    use crate::{compile_artifact, plan_link};

    use super::*;

    const VERTEX: &str = "#version 300 es\n
        in mat2 basis;
        in vec2 point;
        in ivec2 input_ids;
        out vec2 captured;
        flat out ivec2 ids;
        out mat2 columns;
        out vec2 shared_output;
        out vec2 unwritten;
        uniform float gain;
        uniform sampler2D vertex_tex;
        void set_outputs() {
            captured = basis * point + texture(vertex_tex, point).xy;
            ids = input_ids + ivec2(gl_VertexID, gl_InstanceID);
            columns = basis;
            gl_PointSize = 3.0;
        }
        void main() {
            set_outputs();
            shared_output = captured * gain;
            gl_Position = vec4(point, 0.0, 1.0);
        }";

    const FRAGMENT: &str = "#version 300 es\n
        precision mediump float;
        in vec2 shared_output;
        out vec4 color;
        void main() { color = vec4(shared_output, 0.0, 1.0); }";

    fn capture(names: &[&str]) -> Result<CaptureBody, LoweringError> {
        let vertex = compile_artifact(VERTEX, ShaderStage::Vertex).expect("ordinary vertex");
        let fragment =
            compile_artifact(FRAGMENT, ShaderStage::Fragment).expect("ordinary fragment");
        let plan = plan_link(&vertex.prepared, &fragment.prepared).expect("linked stages");
        assert_eq!(
            plan.varyings.len(),
            1,
            "only the fragment-consumed varyings are linked"
        );
        let names = names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>();
        build_capture_body(&vertex.prepared, &plan, &names)
    }

    #[test]
    fn vertex_capture_body_preserves_typed_inputs_and_requested_output_order() {
        let mut body = capture(&[
            "ids",
            "columns",
            "gl_Position",
            "gl_PointSize",
            "captured",
            "unwritten",
        ])
        .expect("capture body");
        assert_eq!(body.input_stride_words, 10);
        assert_eq!(
            body.inputs,
            [
                CaptureInput {
                    name: "basis".into(),
                    kind: TypeKind::Mat2,
                    location: 0,
                    word_offset: 2,
                    word_count: 4
                },
                CaptureInput {
                    name: "point".into(),
                    kind: TypeKind::Vec2,
                    location: 2,
                    word_offset: 6,
                    word_count: 2
                },
                CaptureInput {
                    name: "input_ids".into(),
                    kind: TypeKind::Ivec2,
                    location: 3,
                    word_offset: 8,
                    word_count: 2
                },
            ]
        );
        assert_eq!(
            body.arguments
                .iter()
                .map(|arg| (arg.word_offset, arg.element, arg.word_count))
                .collect::<Vec<_>>(),
            [
                (2, ScalarKind::Float, 2),
                (4, ScalarKind::Float, 2),
                (6, ScalarKind::Float, 2),
                (8, ScalarKind::Sint, 2),
                (0, ScalarKind::Uint, 1),
                (1, ScalarKind::Uint, 1)
            ]
        );
        assert_eq!(
            body.outputs
                .iter()
                .map(|out| (
                    out.name.as_str(),
                    out.kind,
                    out.return_members.len(),
                    out.word_count
                ))
                .collect::<Vec<_>>(),
            [
                ("ids", TypeKind::Ivec2, 1, 2),
                ("columns", TypeKind::Mat2, 2, 4),
                ("gl_Position", TypeKind::Vec4, 1, 4),
                ("gl_PointSize", TypeKind::Float, 1, 1),
                ("captured", TypeKind::Vec2, 1, 2),
                ("unwritten", TypeKind::Vec2, 1, 2),
            ]
        );

        // Use only constant arguments in this test wrapper; the production
        // dispatch may choose a storage ABI independently from the vertex body.
        let vertex = &body.module.functions[body.vertex];
        assert!(vertex.arguments.iter().all(|arg| arg.binding.is_none()));
        let components = vertex
            .expressions
            .iter()
            .find_map(|(_, expression)| match expression {
                Expression::Compose { ty, components }
                    if *ty == vertex.result.as_ref().unwrap().ty =>
                {
                    Some(components)
                },
                _ => None,
            })
            .expect("capture return values");
        let unwritten = body.outputs.last().expect("unwritten").return_members[0] as usize;
        let Expression::Load { pointer } = vertex.expressions[components[unwritten]] else {
            panic!("expected to load unwritten output");
        };
        let Expression::GlobalVariable(var) = vertex.expressions[pointer] else {
            panic!("expected to load the private output");
        };
        let output = &body.module.global_variables[var];
        assert_eq!(output.space, naga::AddressSpace::Private);
        assert!(output.init.is_none_or(|init| matches!(
            body.module.global_expressions[init],
            Expression::ZeroValue(_)
        )));
        assert!(
            !vertex.expressions.iter().any(|(_, value)| matches!(
                value,
                Expression::Unary {
                    op: naga::UnaryOperator::Negate,
                    ..
                }
            )),
            "the capture wrapper must not flip position Y"
        );
        let mut verifier = Function::default();
        let inputs = vertex
            .arguments
            .iter()
            .map(|arg| {
                verifier
                    .expressions
                    .append(Expression::ZeroValue(arg.ty), Span::UNDEFINED)
            })
            .collect();
        let result = verifier
            .expressions
            .append(Expression::CallResult(body.vertex), Span::UNDEFINED);
        verifier.body.push(
            Statement::Call {
                function: body.vertex,
                arguments: inputs,
                result: Some(result),
            },
            Span::UNDEFINED,
        );
        body.module.entry_points.push(EntryPoint {
            name: "verify_capture".into(),
            stage: naga::ShaderStage::Compute,
            early_depth_test: None,
            workgroup_size: [1, 1, 1],
            workgroup_size_overrides: None,
            incoming_ray_payload: None,
            mesh_info: None,
            task_payload: None,
            function: verifier,
        });
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&body.module)
        .expect("compute can call the vertex body");
        let wgsl = naga::back::wgsl::write_string(
            &body.module,
            &info,
            naga::back::wgsl::WriterFlags::empty(),
        )
        .expect("compute WGSL");
        assert!(
            wgsl.contains("@compute") && !wgsl.contains("@vertex"),
            "{wgsl}"
        );
        assert!(wgsl.contains("textureSampleLevel"), "{wgsl}");
        for binding in [0, 1, 2] {
            assert!(
                wgsl.contains(&format!("@group(0) @binding({binding})")),
                "{wgsl}"
            );
        }
        naga::front::wgsl::parse_str(&wgsl).expect("valid compute WGSL");
    }

    #[test]
    fn unknown_and_duplicate_capture_varying_names_are_rejected() {
        for (names, expected) in [
            (&["unavailable"][..], "unknown transform feedback varying"),
            (
                &["captured", "captured"][..],
                "duplicate transform feedback varying",
            ),
        ] {
            assert!(
                matches!(capture(names), Err(LoweringError::UnsupportedShape { what }) if what.contains(expected))
            );
        }
    }
}
