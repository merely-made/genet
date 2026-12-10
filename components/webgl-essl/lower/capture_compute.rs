/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Emit one invocation per submitted vertex. Group zero keeps the linked program's
//! resources; group one contains only the input records and packed output words.

use naga::{
    AddressSpace, ArraySize, BinaryOperator, Binding, Block, BuiltIn, EntryPoint, Expression,
    Function, FunctionArgument, GlobalVariable, Handle, Literal, Module, ResourceBinding, Scalar,
    ScalarKind, ShaderStage, Span, Statement, StorageAccess, Type, TypeInner, VectorSize,
};

use crate::{CompiledShader, LinkedCompileError, ast::TypeKind, plan_link, validate};

use super::capture::{CaptureBody, build_capture_body};
use super::{LoweringError, panic_payload_msg};

pub const CAPTURE_WORKGROUP_SIZE: u32 = 64;

#[derive(Clone, Debug)]
pub struct CaptureShader {
    pub wgsl: String,
    /// Each record starts with vertex ID and instance ID as raw u32.
    pub input_stride_words: u32,
    pub inputs: Vec<CaptureInput>,
    pub varyings: Vec<CaptureVarying>,
}

#[derive(Clone, Debug)]
pub struct CaptureInput {
    pub name: String,
    pub location: u32,
    pub kind: TypeKind,
    pub word_offset: u32,
    pub word_count: u32,
}

#[derive(Clone, Debug)]
pub struct CaptureVarying {
    pub name: String,
    pub kind: TypeKind,
    pub word_count: u32,
}

/// Compile the second entry point using the same linked locations and uniforms
/// as rasterization. Capture is intentionally independent of raster clip-space fixes.
pub fn compile_capture(
    vertex: &CompiledShader,
    fragment: &CompiledShader,
    names: &[String],
) -> Result<CaptureShader, LinkedCompileError> {
    if vertex.stage() != validate::ShaderStage::Vertex
        || fragment.stage() != validate::ShaderStage::Fragment
    {
        return Err(LinkedCompileError::Link("shader stage mismatch".into()));
    }
    let result = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("webgl-essl-capture".into())
            .stack_size(8 * 1024 * 1024)
            .spawn_scoped(scope, move || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let plan = plan_link(
                        &vertex.prepared.tu,
                        &fragment.prepared.tu,
                        &fragment.prepared.reachable_globals,
                    )?;
                    let body = build_capture_body(&vertex.prepared, &plan, names)
                        .map_err(LinkedCompileError::Lower)?;
                    emit_capture(body).map_err(LinkedCompileError::Lower)
                }))
            })
            .map_err(|err| LinkedCompileError::Lower(LoweringError::ThreadSpawn(err.to_string())))?
            .join()
            .map_err(|err| LinkedCompileError::Lower(LoweringError::ThreadJoin(format!("{err:?}"))))
    })?;
    result.map_err(|payload| {
        LinkedCompileError::Lower(LoweringError::NagaPanic(panic_payload_msg(payload)))
    })?
}

fn emit_capture(mut capture: CaptureBody) -> Result<CaptureShader, LoweringError> {
    let module = &mut capture.module;
    let (input, output) = storage_bindings(module);
    let id_type = module.types.insert(
        Type {
            name: None,
            inner: TypeInner::Vector {
                size: VectorSize::Tri,
                scalar: Scalar::U32,
            },
        },
        Span::UNDEFINED,
    );
    let mut function = Function::default();
    function.arguments.push(FunctionArgument {
        name: Some("invocation".into()),
        ty: id_type,
        binding: Some(Binding::BuiltIn(BuiltIn::GlobalInvocationId)),
    });

    let output_stride: u32 = capture.outputs.iter().map(|output| output.word_count).sum();
    let offsets: Vec<_> = (0..capture.input_stride_words.max(output_stride) + 1)
        .map(|value| push(&mut function, Expression::Literal(Literal::U32(value))))
        .collect();
    let id = push(&mut function, Expression::FunctionArgument(0));
    let input = push(&mut function, Expression::GlobalVariable(input));
    let output = push(&mut function, Expression::GlobalVariable(output));

    let start = function.expressions.len();
    let index = push(
        &mut function,
        Expression::AccessIndex { base: id, index: 0 },
    );
    let input_stride = offsets[capture.input_stride_words as usize];
    let words = push(&mut function, Expression::ArrayLength(input));
    let records = binary(&mut function, BinaryOperator::Divide, words, input_stride);
    let outside = binary(&mut function, BinaryOperator::GreaterEqual, index, records);
    emit(&mut function, start);
    function.body.push(
        Statement::If {
            condition: outside,
            accept: Block::from_vec(vec![Statement::Return { value: None }]),
            reject: Block::new(),
        },
        Span::UNDEFINED,
    );

    let start = function.expressions.len();
    let record = binary(&mut function, BinaryOperator::Multiply, index, input_stride);
    let arguments = capture
        .arguments
        .iter()
        .zip(&module.functions[capture.vertex].arguments)
        .map(|(argument, parameter)| {
            let components: Vec<_> = (argument.word_offset
                ..argument.word_offset + argument.word_count)
                .map(|offset| {
                    let index = binary(
                        &mut function,
                        BinaryOperator::Add,
                        record,
                        offsets[offset as usize],
                    );
                    let pointer = push(&mut function, Expression::Access { base: input, index });
                    let word = push(&mut function, Expression::Load { pointer });
                    bitcast(&mut function, word, ScalarKind::Uint, argument.element)
                })
                .collect();
            if let [component] = components.as_slice() {
                *component
            } else {
                push(
                    &mut function,
                    Expression::Compose {
                        ty: parameter.ty,
                        components,
                    },
                )
            }
        })
        .collect();
    emit(&mut function, start);
    let captured = push(&mut function, Expression::CallResult(capture.vertex));
    function.body.push(
        Statement::Call {
            function: capture.vertex,
            arguments,
            result: Some(captured),
        },
        Span::UNDEFINED,
    );

    let start = function.expressions.len();
    let record = binary(
        &mut function,
        BinaryOperator::Multiply,
        index,
        offsets[output_stride as usize],
    );
    let mut offset = 0;
    let mut stores = Vec::new();
    for varying in &capture.outputs {
        let result = module.functions[capture.vertex]
            .result
            .as_ref()
            .expect("capture result");
        let TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            unreachable!("capture returns a typed struct");
        };
        for &member in &varying.return_members {
            let field = push(
                &mut function,
                Expression::AccessIndex {
                    base: captured,
                    index: member,
                },
            );
            let (size, scalar) = match module.types[members[member as usize].ty].inner {
                TypeInner::Scalar(scalar) => (1, scalar),
                TypeInner::Vector { size, scalar } => (size as u32, scalar),
                _ => unreachable!("capture output validation ensures scalar or vector"),
            };
            for component in 0..size {
                let value = if size == 1 {
                    field
                } else {
                    push(
                        &mut function,
                        Expression::AccessIndex {
                            base: field,
                            index: component,
                        },
                    )
                };
                let value = bitcast(&mut function, value, scalar.kind, ScalarKind::Uint);
                let index = binary(&mut function, BinaryOperator::Add, record, offsets[offset]);
                let pointer = push(
                    &mut function,
                    Expression::Access {
                        base: output,
                        index,
                    },
                );
                stores.push(Statement::Store { pointer, value });
                offset += 1;
            }
        }
    }
    emit(&mut function, start);
    for store in stores {
        function.body.push(store, Span::UNDEFINED);
    }
    module.entry_points.push(EntryPoint {
        name: "webgl_capture".into(),
        stage: ShaderStage::Compute,
        early_depth_test: None,
        workgroup_size: [CAPTURE_WORKGROUP_SIZE, 1, 1],
        workgroup_size_overrides: None,
        function,
        mesh_info: None,
        task_payload: None,
        incoming_ray_payload: None,
    });
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(module)
    .map_err(|err| LoweringError::NagaValidate(format!("{err:?}")))?;
    let wgsl =
        naga::back::wgsl::write_string(module, &info, naga::back::wgsl::WriterFlags::empty())
            .map_err(|err| LoweringError::WgslEmit(format!("{err:?}")))?;
    Ok(CaptureShader {
        wgsl,
        input_stride_words: capture.input_stride_words,
        inputs: capture
            .inputs
            .into_iter()
            .map(|input| CaptureInput {
                name: input.name,
                location: input.location,
                kind: input.kind,
                word_offset: input.word_offset,
                word_count: input.word_count,
            })
            .collect(),
        varyings: capture
            .outputs
            .into_iter()
            .map(|varying| CaptureVarying {
                name: varying.name,
                kind: varying.kind,
                word_count: varying.word_count,
            })
            .collect(),
    })
}

fn storage_bindings(module: &mut Module) -> (Handle<GlobalVariable>, Handle<GlobalVariable>) {
    let scalar = module.types.insert(
        Type {
            name: None,
            inner: TypeInner::Scalar(Scalar::U32),
        },
        Span::UNDEFINED,
    );
    let ty = module.types.insert(
        Type {
            name: None,
            inner: TypeInner::Array {
                base: scalar,
                size: ArraySize::Dynamic,
                stride: 4,
            },
        },
        Span::UNDEFINED,
    );
    let mut define = |binding, name: &str, access| {
        module.global_variables.append(
            GlobalVariable {
                name: Some(name.into()),
                space: AddressSpace::Storage { access },
                binding: Some(ResourceBinding { group: 1, binding }),
                ty,
                init: None,
                memory_decorations: Default::default(),
            },
            Span::UNDEFINED,
        )
    };
    let input = define(0, "webgl_capture_inputs", StorageAccess::LOAD);
    let output = define(
        1,
        "webgl_capture_packed",
        StorageAccess::LOAD | StorageAccess::STORE,
    );
    (input, output)
}

fn push(function: &mut Function, expression: Expression) -> Handle<Expression> {
    function.expressions.append(expression, Span::UNDEFINED)
}

fn emit(function: &mut Function, start: usize) {
    function.body.push(
        Statement::Emit(function.expressions.range_from(start)),
        Span::UNDEFINED,
    );
}

fn binary(
    function: &mut Function,
    op: BinaryOperator,
    left: Handle<Expression>,
    right: Handle<Expression>,
) -> Handle<Expression> {
    push(function, Expression::Binary { op, left, right })
}

fn bitcast(
    function: &mut Function,
    expr: Handle<Expression>,
    from: ScalarKind,
    kind: ScalarKind,
) -> Handle<Expression> {
    if from == kind {
        expr
    } else {
        push(
            function,
            Expression::As {
                expr,
                kind,
                convert: None,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_artifact;

    #[test]
    fn linked_capture_emits_compute_and_two_storage_bindings() {
        let vertex = compile_artifact(
            "#version 300 es\nin vec2 point; out vec2 xy; flat out uvec2 ids;\n\
            void main() { xy = point; ids = uvec2(gl_VertexID, gl_InstanceID);\n\
            gl_Position = vec4(point, 0.25, 1.0); }",
            validate::ShaderStage::Vertex,
        )
        .unwrap();
        let fragment = compile_artifact(
            "#version 300 es\nprecision highp float; out vec4 color;\n\
            void main() { color = vec4(1.0); }",
            validate::ShaderStage::Fragment,
        )
        .unwrap();
        let names = ["ids".to_owned(), "xy".to_owned(), "gl_Position".to_owned()];
        let capture = compile_capture(&vertex, &fragment, &names).unwrap();
        let module = naga::front::wgsl::parse_str(&capture.wgsl).unwrap();
        assert_eq!(capture.input_stride_words, 4);
        assert_eq!(capture.inputs[0].word_offset, 2);
        assert_eq!(
            capture
                .varyings
                .iter()
                .map(|v| v.word_count)
                .collect::<Vec<_>>(),
            [2, 2, 4]
        );
        assert_eq!(module.entry_points[0].stage, ShaderStage::Compute);
        assert_eq!(module.entry_points[0].name, "webgl_capture");
        assert_eq!(
            module
                .global_variables
                .iter()
                .filter(|(_, global)| { matches!(global.space, AddressSpace::Storage { .. }) })
                .count(),
            2
        );
    }
}
