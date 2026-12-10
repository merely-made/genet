/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{BinaryOperator, Expression};
use webgl_essl::validate::ShaderStage;
use webgl_essl::{CompileError, compile, compile_artifact, compile_linked, link_compiled};

#[test]
fn pinned_uniform_location_setup_shaders_compile_and_link() {
    let shared_fragment =
        include_str!("../../../tests/wpt/webgl/tests/resources/fragmentShader.frag");
    let noop_fragment =
        include_str!("../../../tests/wpt/webgl/tests/resources/noopUniformShader.frag");
    let cases: [(&str, &str, &[&str]); 3] = [
        (
            include_str!("../../../tests/wpt/webgl/tests/resources/vertexShader.vert"),
            shared_fragment,
            &["u_modelViewProjMatrix"],
        ),
        (
            include_str!("../../../tests/wpt/webgl/tests/resources/structUniformShader.vert"),
            shared_fragment,
            &[
                "u_modelViewProjMatrix",
                "u_struct.x",
                "u_struct.y",
                "u_array[0]",
            ],
        ),
        (
            include_str!("../../../tests/wpt/webgl/tests/resources/floatUniformShader.vert"),
            noop_fragment,
            &["fval", "fval2", "fval3", "fval4"],
        ),
    ];
    for (vertex, fragment, expected_uniforms) in cases {
        let vertex_artifact = compile_artifact(vertex, ShaderStage::Vertex).expect("setup vertex");
        let fragment_artifact =
            compile_artifact(fragment, ShaderStage::Fragment).expect("setup fragment");
        let direct = compile_linked(vertex, fragment).expect("setup program");
        let retained = link_compiled(&vertex_artifact, &fragment_artifact).expect("retained link");
        assert_eq!(direct.reflection, retained.reflection);
        let active: Vec<_> = retained
            .reflection
            .active_uniforms
            .iter()
            .map(|uniform| uniform.name.as_str())
            .collect();
        assert_eq!(active, expected_uniforms);
        validated_wgsl(&direct.fragment_wgsl);
    }
}

#[test]
fn float_arithmetic_broadcasts_without_swapping_subtraction_or_division() {
    for version in ["", "#version 300 es\n"] {
        for (vector, position) in [
            ("vec2", "vec4(value, 0.0, 1.0)"),
            ("vec3", "vec4(value, 1.0)"),
            ("vec4", "value"),
        ] {
            for (symbol, operator) in [
                ("+", BinaryOperator::Add),
                ("-", BinaryOperator::Subtract),
                ("*", BinaryOperator::Multiply),
                ("/", BinaryOperator::Divide),
            ] {
                for scalar_first in [false, true] {
                    let args = if scalar_first { ("s", "v") } else { ("v", "s") };
                    let shader = format!(
                        "{version}uniform {vector} v; uniform float s;
                         void main() {{ {vector} value = {} {symbol} {}; gl_Position = {position}; }}",
                        args.0, args.1
                    );
                    let compiled = compile(&shader, ShaderStage::Vertex).expect("float arithmetic");
                    let module = validated_wgsl(&compiled.wgsl);
                    let (expressions, left, right) = module
                        .functions
                        .iter()
                        .find_map(|(_, function)| {
                            function.expressions.iter().find_map(
                                |(_, expression)| match *expression {
                                    Expression::Binary { op, left, right } if op == operator => {
                                        Some((&function.expressions, left, right))
                                    },
                                    _ => None,
                                },
                            )
                        })
                        .expect("operation in emitted WGSL");
                    if operator != BinaryOperator::Multiply {
                        let broadcast = |operand| {
                            matches!(
                                expressions[operand],
                                Expression::Splat { .. } | Expression::Compose { .. }
                            )
                        };
                        assert_eq!(
                            (broadcast(left), broadcast(right)),
                            (scalar_first, !scalar_first)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn float_compound_broadcast_and_invalid_operand_types() {
    for version in ["", "#version 300 es\n"] {
        let shader = format!(
            "{version}uniform vec3 v; uniform float s;
             struct Shade {{ vec3 color; }};
             void main() {{ Shade shade = Shade(v); shade.color /= s; gl_Position = vec4(shade.color, 1.0); }}"
        );
        let compiled = compile(&shader, ShaderStage::Vertex).expect("float compound broadcast");
        validated_wgsl(&compiled.wgsl);
        for (vector, expression) in [
            ("vec3", "v + 2"),
            ("vec3", "2 / v"),
            ("ivec3", "v - 2.0"),
            ("vec3", "v + vec2(1.0)"),
        ] {
            let invalid = format!(
                "{version}uniform {vector} v;
                 void main() {{ gl_Position = vec4(vec3({expression}), 1.0); }}"
            );
            assert!(matches!(
                compile_artifact(&invalid, ShaderStage::Vertex),
                Err(CompileError::Check(_))
            ));
        }
    }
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
