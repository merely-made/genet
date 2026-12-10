/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{BinaryOperator, Block, Expression, Function, Statement};
use webgl_essl::compile;
use webgl_essl::validate::ShaderStage;

fn shader_source(version: u32, body: &str) -> String {
    let (directive, output_decl, output) = if version == 300 {
        ("#version 300 es", "out vec4 color;", "color")
    } else {
        ("#version 100", "", "gl_FragColor")
    };
    format!(
        "{directive}\nprecision mediump float;\n{output_decl}\n\
         uniform float threshold;\nvoid main() {{ {body} {output} = result; }}"
    )
}

fn emits_increment(function: &Function, block: &Block) -> bool {
    block.iter().any(|statement| {
        let Statement::Emit(range) = statement else {
            return false;
        };
        range.clone().any(|handle| {
            matches!(
                function.expressions[handle],
                Expression::Binary {
                    op: BinaryOperator::Add,
                    ..
                }
            )
        })
    })
}

#[test]
fn rhs_side_effects_stay_in_the_correct_branch() {
    let body = "int a = 0; int b = 0; bool left = threshold > 0.0;
                bool both = left && (++a > 0);
                bool either = left || (++b > 0);
                vec4 result = vec4(a, b, both, either);";
    for version in [100, 300] {
        let source = shader_source(version, body);
        let result = compile(&source, ShaderStage::Fragment).expect("compile");
        let wgsl = naga::front::wgsl::parse_str(&result.wgsl).expect("emitted WGSL");
        let branch_increments = wgsl
            .functions
            .iter()
            .flat_map(|(_, function)| {
                function.body.iter().filter_map(|statement| {
                    let Statement::If { accept, reject, .. } = statement else {
                        return None;
                    };
                    Some((
                        emits_increment(function, accept),
                        emits_increment(function, reject),
                    ))
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            branch_increments,
            [(true, false), (false, true)],
            "{}",
            result.wgsl
        );
    }
}

#[test]
fn logical_expressions_nest_and_form_loop_conditions() {
    let source = shader_source(
        300,
        "int a = 0;
         while (a < 2 && (threshold > 0.0 || ++a < 3)) { ++a; }
         do { ++a; } while (a < 5 && threshold > 0.0);
         vec4 result = vec4(a);",
    );
    compile(&source, ShaderStage::Fragment).expect("compile nested control flow");
}

#[test]
fn constructor_results_can_be_checked_by_index() {
    let body = "vec2 v = vec2(threshold, 1.0);
                bvec2 b = bvec2(false, true);
                mat2 m = mat2(v, 0.0, 1.0);
                vec4 result = vec4(0.0);
                if (v[0] == threshold && b[1] == true && m[0][1] == 1.0) {
                    result = vec4(1.0);
                }";
    for version in [100, 300] {
        compile(&shader_source(version, body), ShaderStage::Fragment)
            .expect("compile indexed comparison");
    }
    let source = shader_source(
        300,
        "ivec2 v = ivec2(1, 5); int i = int(threshold); vec4 result = vec4(v[i]);",
    );
    compile(&source, ShaderStage::Fragment).expect("compile ESSL 300 dynamic vector index");
}

#[test]
fn invalid_logical_operands_and_vector_indices_fail() {
    for version in [100, 300] {
        for body in [
            "bool b = true && 1; vec4 result = vec4(b);",
            "vec2 v = vec2(1.0); vec4 result = vec4(v[0.0]);",
            "vec2 v = vec2(1.0); vec4 result = vec4(v[2]);",
            "vec2 v = vec2(1.0); vec4 result = vec4(v[-1]);",
        ] {
            assert!(
                compile(&shader_source(version, body), ShaderStage::Fragment).is_err(),
                "ESSL {version}: {body}"
            );
        }
    }
}
