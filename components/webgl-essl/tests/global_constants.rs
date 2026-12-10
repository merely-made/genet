/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::compile;
use webgl_essl::validate::ShaderStage;

fn fragment(version: u32, declarations: &str, body: &str) -> String {
    let (directive, output_decl, output) = if version == 300 {
        ("#version 300 es", "out vec4 color;", "color")
    } else {
        ("#version 100", "", "gl_FragColor")
    };
    format!(
        "{directive}\nprecision mediump float;\n{output_decl}\n{declarations}\n\
         void main() {{ {body} {output} = result; }}"
    )
}

#[test]
fn references_arithmetic_and_constructors_fold_before_emission() {
    let declarations = "
        const float base = abs(-0.125) * 2.0;
        const vec2 column = vec2(base, max(base, 0.5));
        const mat2 matrix = mat2(column, vec2(0.75, 1.0));
        const vec4 channels = vec4(matrix);
        const bool match_color = channels.r == 0.25 && channels.g == 0.5;
        const int dead = false ? (1 / 0) : 2;
        const float color_value = match_color ? channels[dead] : 0.0;";
    for version in [100, 300] {
        let shader = fragment(version, declarations, "vec4 result = vec4(color_value);");
        let compiled = compile(&shader, ShaderStage::Fragment).expect("fold constants");
        assert!(compiled.wgsl.contains("0.75f"), "{}", compiled.wgsl);
        assert!(!compiled.wgsl.contains("abs("), "{}", compiled.wgsl);
        assert!(!compiled.wgsl.contains("max("), "{}", compiled.wgsl);
        assert!(!compiled.wgsl.contains("if ("), "{}", compiled.wgsl);
    }
}

#[test]
fn essl_300_integer_constant_operators_remain_version_gated() {
    let integer = "const int value = (9 % 4) | 4;";
    let body = "vec4 result = vec4(value);";
    let compiled = compile(&fragment(300, integer, body), ShaderStage::Fragment)
        .expect("ESSL 300 integer constants");
    assert!(compiled.wgsl.contains("5i"), "{}", compiled.wgsl);
    assert!(compile(&fragment(100, integer, body), ShaderStage::Fragment).is_err());
    assert!(
        compile(
            &fragment(300, "const float value = 9.0 % 4.0;", body),
            ShaderStage::Fragment
        )
        .is_err()
    );
}

#[test]
fn struct_constants_are_available_in_functions_and_can_be_shadowed() {
    let declarations = "
        struct Rgb { vec2 rg; float b; };
        const Rgb green = Rgb(vec2(0.0, 1.0), 0.0);
        const float alpha = 1.0;
        vec4 shade() { return vec4(green.rg, green.b, alpha); }";
    let body = "float alpha = 0.0; alpha = 0.5; vec4 result = shade() * alpha;";
    for version in [100, 300] {
        let shader = fragment(version, declarations, body);
        compile(&shader, ShaderStage::Fragment).expect("constant struct and mutable shadow");
    }
}

#[test]
fn invalid_global_constants_do_not_reach_shader_emission() {
    for version in [100, 300] {
        for declarations in [
            "const float missing;",
            "uniform float u; const float value = u;",
            "const float value = value;",
            "const int value = 1.5;",
            "float user() { return 1.0; } const float value = user();",
            "bool user() { return true; } const bool value = true || user();",
        ] {
            let shader = fragment(version, declarations, "vec4 result = vec4(0.0);");
            assert!(compile(&shader, ShaderStage::Fragment).is_err(), "{shader}");
        }
        for body in [
            "channels.r = 2.0; vec4 result = channels;",
            "++channels[1]; vec4 result = channels;",
        ] {
            let shader = fragment(version, "const vec4 channels = vec4(1.0);", body);
            assert!(compile(&shader, ShaderStage::Fragment).is_err(), "{shader}");
        }
    }
}
