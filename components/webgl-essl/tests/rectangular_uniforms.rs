/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{AddressSpace, TypeInner};
use webgl_essl::ast::TypeKind;
use webgl_essl::reflect::UniformStorage;
use webgl_essl::validate::ShaderStage;
use webgl_essl::{CompileError, compile, compile_artifact, compile_linked};

const FRAGMENT: &str =
    include_str!("../../../tests/wpt/webgl/tests/resources/noopUniformShaderES3.frag");

#[test]
fn pinned_rectangular_uniforms_have_the_emitted_column_major_layout() {
    let vertex =
        include_str!("../../../tests/wpt/webgl/tests/resources/matForWebGL2UniformShader.vert");
    let linked = compile_linked(vertex, FRAGMENT).expect("pinned rectangular uniform shader pair");
    let vertex = validated_wgsl(&linked.vertex_wgsl);
    validated_wgsl(&linked.fragment_wgsl);
    let block = block_members(&vertex);
    let expected = [
        ("mval2x3", TypeKind::Mat2x3, (2, 3), 16),
        ("mval2x4", TypeKind::Mat2x4, (2, 4), 16),
        ("mval3x2", TypeKind::Mat3x2, (3, 2), 8),
        ("mval3x4", TypeKind::Mat3x4, (3, 4), 16),
        ("mval4x2", TypeKind::Mat4x2, (4, 2), 8),
        ("mval4x3", TypeKind::Mat4x3, (4, 3), 16),
    ];
    assert_eq!(linked.reflection.active_uniforms.len(), expected.len());
    for (uniform, (name, ty, shape, stride)) in
        linked.reflection.active_uniforms.iter().zip(expected)
    {
        assert_eq!(
            (uniform.name.as_str(), uniform.kind, uniform.size),
            (name, ty, 1)
        );
        assert_eq!(ty.matrix_dimensions(), Some(shape));
        let UniformStorage::Block {
            member_index,
            byte_offset,
            matrix_stride,
            ..
        } = uniform.storage
        else {
            panic!("matrix needs a block member");
        };
        assert_eq!(matrix_stride, Some(stride));
        let member = &block[member_index as usize];
        assert_eq!(member.offset, byte_offset);
        let TypeInner::Matrix { columns, rows, .. } = vertex.types[member.ty].inner else {
            panic!("must emit a physical matrix");
        };
        assert_eq!((u32::from(columns), u32::from(rows)), shape);
    }
}

#[test]
fn padded_rectangular_array_and_transposition_preserve_columns_and_rows() {
    let source = "#version 300 es\n
        uniform mat3x2 columns[2];
        uniform mat2x3 left;
        uniform mat4x2 right;
        uniform uint index;
        const mat2x3 literal = mat2x3(1.0, 2.0, 3.0, 4.0, 5.0, 6.0);
        const mat3x2 rearranged = transpose(literal);
        void main() {
            mat4x3 multiplied = left * right;
            mat3x4 transposed = transpose(multiplied);
            mat4x3 widened = mat4x3(literal);
            mat2x2 squareAlias = mat2x2(1.0);
            vec3 fromRow = vec4(1.0) * transposed;
            mat3x2 component = matrixCompMult(columns[1], outerProduct(vec2(1.0), vec3(1.0)));
            vec2 selected = component[index];
            gl_Position = vec4(fromRow + widened[3], selected.y + squareAlias[1].x + rearranged[2].y);
        }";
    let linked = compile_linked(source, FRAGMENT)
        .expect("rectangular construction, transpose, multiplication and columns");
    let module = validated_wgsl(&linked.vertex_wgsl);
    let block = block_members(&module);
    let uniform = &linked.reflection.active_uniforms[0];
    assert_eq!(
        (uniform.name.as_str(), uniform.kind, uniform.size),
        ("columns[0]", TypeKind::Mat3x2, 2)
    );
    let UniformStorage::Block {
        member_index,
        array_stride: Some(32),
        matrix_stride: Some(8),
        ..
    } = uniform.storage
    else {
        panic!(
            "mat3x2 requires an 8-byte column stride inside a 32-byte array element: {:?}",
            uniform.storage
        );
    };
    let TypeInner::Array {
        base, stride: 32, ..
    } = module.types[block[member_index as usize].ty].inner
    else {
        panic!("must emit a physical padded array");
    };
    let TypeInner::Struct { members, .. } = &module.types[base].inner else {
        panic!("expected physical element padding");
    };
    assert!(matches!(
        module.types[members[0].ty].inner,
        TypeInner::Matrix {
            columns: naga::VectorSize::Tri,
            rows: naga::VectorSize::Bi,
            ..
        }
    ));
}

#[test]
fn rectangular_profile_inner_dimensions_and_columns_are_checked() {
    let query = "uniform mat2x3 m; void main() { gl_Position = vec4(m * vec2(1.0), 1.0); }";
    assert!(matches!(
        compile_artifact(query, ShaderStage::Vertex),
        Err(CompileError::Parse(_))
    ));
    assert!(compile_artifact(&format!("#version 300 es\n{query}"), ShaderStage::Vertex).is_ok());
    let square_transpose =
        "uniform mat2 m; void main() { gl_Position = vec4(transpose(m)[0], 0.0, 1.0); }";
    assert!(matches!(
        compile_artifact(square_transpose, ShaderStage::Vertex),
        Err(CompileError::Check(_))
    ));
    assert!(
        compile_artifact(
            &format!("#version 300 es\n{square_transpose}"),
            ShaderStage::Vertex
        )
        .is_ok()
    );

    let multiply = "#version 300 es\n
        uniform mat2x3 left;
        uniform mat4x3 right;
        void main() { gl_Position = vec4((left * right)[0], 1.0); }";
    assert!(matches!(
        compile_artifact(multiply, ShaderStage::Vertex),
        Err(CompileError::Check(_))
    ));

    let outside = "#version 300 es\n
        uniform mat2x3 matrix;
        void main() { gl_Position = vec4(matrix[2], 1.0); }";
    assert!(matches!(
        compile_artifact(outside, ShaderStage::Vertex),
        Err(CompileError::Lower(_))
    ));
    let legacy = "float mat2x3(float value) { return value; } void main() { gl_Position = vec4(mat2x3(1.0)); }";
    let shader = compile(legacy, ShaderStage::Vertex)
        .expect("ESSL 100 has not reserved rectangular type names");
    validated_wgsl(&shader.wgsl);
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

fn block_members(module: &naga::Module) -> &[naga::StructMember] {
    let (_, block) = module
        .global_variables
        .iter()
        .find(|(_, global)| global.space == AddressSpace::Uniform)
        .expect("emitted uniform block");
    let TypeInner::Struct { members, .. } = &module.types[block.ty].inner else {
        panic!("block must have a struct type");
    };
    members
}
