/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{AddressSpace, ScalarKind, TypeInner};
use webgl_essl::ast::TypeKind;
use webgl_essl::reflect::UniformStorage;
use webgl_essl::validate::ShaderStage;
use webgl_essl::{CompileError, LinkedCompileError, compile, compile_artifact, compile_linked};

#[test]
fn pinned_boolean_uniforms_have_integer_storage_and_boolean_reflection() {
    let vertex = include_str!("../../../tests/wpt/webgl/tests/resources/boolUniformShader.vert");
    let fragment = include_str!("../../../tests/wpt/webgl/tests/resources/noopUniformShader.frag");
    let linked = compile_linked(vertex, fragment).expect("pinned ESSL 100 boolean uniforms");
    let module = validated_wgsl(&linked.vertex_wgsl);
    let members = uniform_members(&module);
    for (uniform, (name, kind, lanes)) in linked.reflection.active_uniforms.iter().zip([
        ("bval", TypeKind::Bool, 1),
        ("bval2", TypeKind::Bvec2, 2),
        ("bval3", TypeKind::Bvec3, 3),
        ("bval4", TypeKind::Bvec4, 4),
    ]) {
        assert_eq!(
            (uniform.name.as_str(), uniform.kind, uniform.size),
            (name, kind, 1)
        );
        let UniformStorage::Block {
            member_index,
            byte_offset,
            ..
        } = uniform.storage
        else {
            panic!("Boolean uniform must live in the linked block");
        };
        let member = &members[member_index as usize];
        assert_eq!(byte_offset, member.offset);
        assert_eq!(
            numeric_shape(&module.types[member.ty].inner),
            (ScalarKind::Sint, lanes)
        );
    }
    assert_eq!(linked.reflection.active_uniforms.len(), 4);
    validated_wgsl(&linked.fragment_wgsl);
}

#[test]
fn boolean_uniform_arrays_keep_array_stride_and_logical_element_type() {
    let vertex = "#version 300 es\n
        uniform bool choices[3];
        uniform bvec3 masks[2];
        uniform int index;
        void main() {
            gl_Position = vec4(choices[index] && masks[1].z ? 1.0 : 0.0);
        }";
    let fragment = "#version 300 es\n
        precision mediump float;
        out vec4 color;
        void main() { color = vec4(1.0); }";
    let linked = compile_linked(vertex, fragment).expect("ESSL 300 boolean uniform arrays");
    let module = validated_wgsl(&linked.vertex_wgsl);
    let members = uniform_members(&module);
    for (uniform, (name, kind, size, lanes)) in linked.reflection.active_uniforms.iter().zip([
        ("choices[0]", TypeKind::Bool, 3, 1),
        ("masks[0]", TypeKind::Bvec3, 2, 3),
    ]) {
        assert_eq!(
            (uniform.name.as_str(), uniform.kind, uniform.size),
            (name, kind, size)
        );
        assert_eq!(uniform.array_length, Some(size));
        let UniformStorage::Block {
            member_index,
            byte_offset,
            array_stride: Some(16),
            ..
        } = uniform.storage
        else {
            panic!("expected 16-byte array elements");
        };
        let member = &members[member_index as usize];
        assert_eq!(byte_offset, member.offset);
        let TypeInner::Array {
            base, stride: 16, ..
        } = &module.types[member.ty].inner
        else {
            panic!("expected real WGSL array storage");
        };
        let element = match &module.types[*base].inner {
            TypeInner::Struct { members, .. } => &module.types[members[0].ty].inner,
            element => element,
        };
        assert_eq!(numeric_shape(element), (ScalarKind::Sint, lanes));
    }
    assert_eq!(linked.reflection.active_uniforms.len(), 3);
    validated_wgsl(&linked.fragment_wgsl);
}

#[test]
fn boolean_logic_stays_typed_and_mismatched_cross_stage_declarations_fail() {
    for version in ["", "#version 300 es\n"] {
        let invalid = format!(
            "{version}uniform bvec2 masks; void main() {{ gl_Position = vec4(1.0); bool ok = true && masks; }}"
        );
        assert!(matches!(
            compile_artifact(&invalid, ShaderStage::Vertex),
            Err(CompileError::Check(_))
        ));
    }
    let vertex = "uniform bool choice; void main() { gl_Position = vec4(choice ? 1.0 : 0.0); }";
    let fragment = "precision mediump float; uniform int choice; void main() { gl_FragColor = vec4(float(choice)); }";
    assert!(matches!(
        compile_linked(vertex, fragment),
        Err(LinkedCompileError::Link(_))
    ));
}

#[test]
fn conditional_uniform_branches_keep_their_side_effects_inside_the_selection() {
    let vertex = "
        uniform bool choose;
        void main() {
            float on_true = 0.0;
            float on_false = 0.0;
            float result = choose ? (on_true = 1.0) : (on_false = 2.0);
            gl_Position = vec4(result, on_true, on_false, 1.0);
        }";
    let shader = compile(vertex, ShaderStage::Vertex).expect("lazy conditional");
    let module = validated_wgsl(&shader.wgsl);
    let branches = module.functions.iter().find_map(|(_, function)| {
        function.body.iter().find_map(|statement| match statement {
            naga::Statement::If { accept, reject, .. } => Some((accept, reject)),
            _ => None,
        })
    });
    let (accept, reject) = branches.expect("expression conditional lowers to control flow");
    let number_of_stores = |block: &naga::Block| {
        block
            .iter()
            .filter(|statement| matches!(statement, naga::Statement::Store { .. }))
            .count()
    };
    // Each arm writes its own local as well as the lowered phi result.
    assert_eq!((number_of_stores(accept), number_of_stores(reject)), (2, 2));
}

#[test]
fn unsigned_uniforms_use_unsigned_lanes_through_the_linked_block() {
    let vertex = "#version 300 es\n
        uniform highp uint highBit;
        uniform uvec2 pairs[3];
        uniform uvec3 triple;
        uniform uvec4 quad;
        const uint signBit = 0x80000000U;
        void main() {
            uvec2 selected = (pairs[1u] >> 1) + 1u;
            selected += 2u;
            bool bits = highBit >= signBit && selected != uvec2(0u);
            gl_Position = vec4(vec2(selected), float(triple.z), float(quad.w)) * float(bits);
        }";
    let fragment = "#version 300 es\n
        precision mediump float;
        uniform highp uint highBit;
        uniform uvec2 pairs[3];
        uniform uint index;
        out vec4 color;
        void main() {
            color = vec4(vec2(pairs[index]), float(highBit / 2u), 1.0);
        }";
    let linked = compile_linked(vertex, fragment).expect("ESSL 300 unsigned uniforms");
    let module = validated_wgsl(&linked.vertex_wgsl);
    let members = uniform_members(&module);
    let expected = [
        ("highBit", TypeKind::Uint, 1, 1, None),
        ("pairs[0]", TypeKind::Uvec2, 2, 3, Some(16)),
        ("triple", TypeKind::Uvec3, 3, 1, None),
        ("quad", TypeKind::Uvec4, 4, 1, None),
        ("index", TypeKind::Uint, 1, 1, None),
    ];
    assert_eq!(linked.reflection.active_uniforms.len(), expected.len());
    for (uniform, (name, kind, lanes, size, stride)) in
        linked.reflection.active_uniforms.iter().zip(expected)
    {
        assert_eq!(
            (uniform.name.as_str(), uniform.kind, uniform.size),
            (name, kind, size)
        );
        let UniformStorage::Block {
            member_index,
            byte_offset,
            array_stride,
            ..
        } = uniform.storage
        else {
            panic!("unsigned uniform must live in the linked block");
        };
        assert_eq!(array_stride, stride);
        let member = &members[member_index as usize];
        assert_eq!(member.offset, byte_offset);
        let ty = match module.types[member.ty].inner {
            TypeInner::Array { base, stride, .. } => {
                assert_eq!(stride, 16);
                let TypeInner::Struct { members, .. } = &module.types[base].inner else {
                    panic!("uvec2 array element needs physical padding");
                };
                members[0].ty
            },
            _ => member.ty,
        };
        assert_eq!(
            numeric_shape(&module.types[ty].inner),
            (ScalarKind::Uint, lanes)
        );
    }
    validated_wgsl(&linked.fragment_wgsl);
}

#[test]
fn pinned_unsigned_uniform_shader_links_with_its_runner_fragment() {
    let vertex = include_str!("../../../tests/wpt/webgl/tests/resources/uintUniformShader.vert");
    let fragment =
        include_str!("../../../tests/wpt/webgl/tests/resources/noopUniformShaderES3.frag");
    let linked = compile_linked(vertex, fragment).expect("pinned ESSL 300 unsigned uniforms");
    assert_eq!(
        linked
            .reflection
            .active_uniforms
            .iter()
            .map(|uniform| (uniform.name.as_str(), uniform.kind))
            .collect::<Vec<_>>(),
        [
            ("uval", TypeKind::Uint),
            ("uval2", TypeKind::Uvec2),
            ("uval3", TypeKind::Uvec3),
            ("uval4", TypeKind::Uvec4)
        ]
    );
    validated_wgsl(&linked.vertex_wgsl);
    validated_wgsl(&linked.fragment_wgsl);
}

#[test]
fn lowering_integer_ops_does_not_enable_essl300_operators_in_essl100() {
    let shader = "uniform int flags;
        void main() { gl_Position = vec4(float((~flags >> 2) % 5)); }";
    assert!(matches!(
        compile_artifact(shader, ShaderStage::Vertex),
        Err(CompileError::Validate(_))
    ));
    let compiled = compile(&format!("#version 300 es\n{shader}"), ShaderStage::Vertex)
        .expect("ESSL 300 signed bitwise and remainder");
    validated_wgsl(&compiled.wgsl);
}

#[test]
fn unsigned_types_and_literals_are_profile_specific_without_reserving_essl100_identifiers() {
    let vertex = "void main() { gl_Position = vec4(float(uint(2))); }";
    assert!(matches!(
        compile_artifact(vertex, ShaderStage::Vertex),
        Err(CompileError::Check(_))
    ));
    assert!(matches!(
        compile_artifact(
            "uniform uint test; void main() { gl_Position = vec4(1.0); }",
            ShaderStage::Vertex
        ),
        Err(CompileError::Parse(_))
    ));
    assert!(matches!(
        compile_artifact(
            "void main() { gl_Position = vec4(float(2u)); }",
            ShaderStage::Vertex
        ),
        Err(CompileError::Parse(_))
    ));

    let legacy = "float uint(int uvec2) { return float(uvec2); }
        void main() { gl_Position = vec4(uint(2)); }";
    assert!(compile_artifact(legacy, ShaderStage::Vertex).is_ok());
    assert!(matches!(
        compile_artifact(&format!("#version 300 es\n{legacy}"), ShaderStage::Vertex),
        Err(CompileError::Parse(_))
    ));

    let mixed = "#version 300 es\n
        uniform uint test;
        void main() { gl_Position = vec4(float(test + 1)); }";
    assert!(matches!(
        compile_artifact(mixed, ShaderStage::Vertex),
        Err(CompileError::Check(_))
    ));
    let overflow = "#version 300 es\n
        void main() { gl_Position = vec4(float(4294967296u)); }";
    assert!(matches!(
        compile_artifact(overflow, ShaderStage::Vertex),
        Err(CompileError::Parse(_))
    ));
}

fn validated_wgsl(source: &str) -> naga::Module {
    let module = naga::front::wgsl::parse_str(source).expect("parse emitted WGSL");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("validate emitted WGSL");
    module
}

fn uniform_members(module: &naga::Module) -> &[naga::StructMember] {
    let (_, block) = module
        .global_variables
        .iter()
        .find(|(_, global)| global.space == AddressSpace::Uniform)
        .expect("linked uniform block");
    let TypeInner::Struct { members, .. } = &module.types[block.ty].inner else {
        panic!("linked uniform block must be a struct");
    };
    members
}

fn numeric_shape(ty: &TypeInner) -> (ScalarKind, u32) {
    match ty {
        TypeInner::Scalar(scalar) => {
            assert_eq!(scalar.width, 4);
            (scalar.kind, 1)
        },
        TypeInner::Vector { size, scalar } => {
            assert_eq!(scalar.width, 4);
            (scalar.kind, u32::from(*size))
        },
        other => panic!("expected numeric scalar or vector, got {other:?}"),
    }
}
