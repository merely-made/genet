/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::validate::ShaderStage;
use webgl_essl::{CompileError, compile};

fn fragment_source(version: u32, body: &str) -> String {
    let header = if version == 300 {
        "#version 300 es\nprecision mediump float;\nout vec4 color;"
    } else {
        "precision mediump float;"
    };
    let target = if version == 300 {
        "color"
    } else {
        "gl_FragColor"
    };
    format!("{header}\nvoid main() {{\n{body}\n{target} = result;\n}}")
}

#[test]
fn numeric_constructors_compile_in_essl_100_and_300() {
    let cases = [
        "ivec3 v = ivec3(-3); vec4 result = vec4(v, true);",
        "bvec3 v = bvec3(ivec4(0, 2, -3, 0)); vec4 result = vec4(v, 1);",
        "bvec2 v = bvec2(-0.25, 0.0); vec4 result = vec4(v, false, 1);",
        "vec2 v = vec2(0.25, vec4(0.5)); vec4 result = vec4(v, 0, 1);",
        "float f = float(ivec2(3, 4)); vec4 result = vec4(f);",
        "int i = int(-3.75); vec4 result = vec4(i);",
        "vec4 result = vec4(mat2(ivec4(1, 2, 3, 4)));",
        "vec4 result = vec4(mat2(mat3(mat2(ivec2(1, 2), true, 4.0))));",
        "vec4 result = vec4(mat2(3));",
    ];
    for version in [100, 300] {
        for body in cases {
            let source = fragment_source(version, body);
            let result = compile(&source, ShaderStage::Fragment)
                .unwrap_or_else(|error| panic!("ESSL {version}: {body}: {error:?}"));
            assert!(result.wgsl.contains("@fragment"), "{}", result.wgsl);
        }
    }
}

#[test]
fn extra_or_nonnumeric_constructor_arguments_are_rejected() {
    let cases = [
        "vec4 result = vec4(vec4(1.0), 2.0);",
        "vec4 result = vec4(vec3(1.0), vec2(0.0), 2.0);",
        "vec4 result = vec4(vec2(1.0));",
        "vec4 result = vec4(mat2(mat2(1.0), 2.0));",
        "vec4 result = vec4(float(1.0, 2.0));",
    ];
    for version in [100, 300] {
        for body in cases {
            let source = fragment_source(version, body);
            let result = compile(&source, ShaderStage::Fragment);
            assert!(
                matches!(result, Err(CompileError::Check(_))),
                "ESSL {version}: {body}: {result:?}"
            );
        }
    }
    let source = "precision mediump float; uniform sampler2D s;\n\
                  void main() { gl_FragColor = vec4(vec4(1.0), s); }";
    assert!(matches!(
        compile(source, ShaderStage::Fragment),
        Err(CompileError::Check(_))
    ));
}
