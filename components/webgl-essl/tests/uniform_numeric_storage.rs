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
