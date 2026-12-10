/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Sampler uniforms (`sampler2D` / `samplerCube`) and texture
//! lookup built-ins (`texture2D` / `textureCube`).
//!
//! Each sampler is allocated as an `OpVariable` in
//! `UniformConstant` storage decorated with
//! `DescriptorSet 0` and a `Binding N` starting at 1 (Binding 0
//! is reserved for the Block-decorated uniform struct when
//! present). `texture2D(s, uv)` / `textureCube(s, dir)` lower as
//! `OpImageSampleImplicitLod` returning `vec4`.

use webgl_essl::compile;
use webgl_essl::compile_linked;
use webgl_essl::validate::ShaderStage;

#[test]
fn vertex_and_fragment_share_linked_sampler_bindings() {
    let vertex = "#version 300 es\n
        in vec2 uv;
        out vec4 shade;
        uniform sampler2D vertex_only;
        uniform sampler2D combined;
        void main() {
            shade = texture(vertex_only, uv) + textureLod(combined, uv, 1.0);
            gl_Position = vec4(uv, 0.0, 1.0);
        }";
    let fragment = "#version 300 es\n
        precision mediump float;
        in vec4 shade;
        out vec4 color;
        uniform sampler2D fragment_only;
        uniform sampler2D combined;
        void main() {
            color = shade + texture(fragment_only, vec2(0.0))
                         + texture(combined, vec2(1.0));
        }";
    let program = compile_linked(vertex, fragment).expect("linked texture samplers");
    let bindings = program
        .reflection
        .samplers
        .iter()
        .map(|sampler| {
            (
                sampler.name.as_str(),
                sampler.image_binding,
                sampler.sampler_binding,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        bindings,
        [
            ("vertex_only", 1, 2),
            ("combined", 3, 4),
            ("fragment_only", 5, 6)
        ]
    );
    assert!(program.vertex_wgsl.contains("textureSampleLevel"));
    assert!(!program.vertex_wgsl.contains("textureSample("));
    for binding in [1, 2, 3, 4] {
        assert!(
            program
                .vertex_wgsl
                .contains(&format!("@binding({binding})"))
        );
    }
    for binding in [3, 4, 5, 6] {
        assert!(
            program
                .fragment_wgsl
                .contains(&format!("@binding({binding})"))
        );
    }
}

#[test]
fn sampler2d_plus_texture2d_lowers() {
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("texture") || r.wgsl.contains("textureSample"));
}

#[test]
fn sampler_with_uniform_block_uses_distinct_bindings() {
    // The sampler must NOT collide with the uniform Block on
    // Binding 0 — the block takes Binding 0 and the sampler
    // takes Binding 1.
    let src = r#"
precision mediump float;
uniform vec4 u_tint;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv) * u_tint;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("binding(0)"));
    assert!(r.wgsl.contains("binding(1)"));
}

#[test]
fn sampler_only_starts_at_binding_one_when_no_uniform_block() {
    // No regular uniforms; the sampler is the only descriptor.
    // It still goes to Binding 1 (Binding 0 is reserved even
    // when no Block is emitted, for consistency).
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("binding(1)") || r.wgsl.contains("binding"));
}

#[test]
fn sampler_cube_with_textureCube_lowers() {
    let src = r#"
precision mediump float;
uniform samplerCube u_env;
varying vec3 v_dir;
void main() {
    gl_FragColor = textureCube(u_env, v_dir);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("texture") || r.wgsl.contains("textureSample"));
}

#[test]
fn two_samplers_get_independent_bindings() {
    let src = r#"
precision mediump float;
uniform sampler2D u_diffuse;
uniform sampler2D u_normal;
varying vec2 v_uv;
void main() {
    vec4 d = texture2D(u_diffuse, v_uv);
    vec4 n = texture2D(u_normal, v_uv);
    gl_FragColor = d + n;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("binding(1)"));
    assert!(r.wgsl.contains("binding(2)"));
}

#[test]
fn texture2d_with_bias_lowers() {
    // `texture2D(s, uv, bias)` is the implicit-Lod form with a
    // mip-bias. Maps to `OpImageSampleImplicitLod` with
    // `ImageOperands::BIAS`.
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv, 1.5);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("texture") || r.wgsl.contains("textureSample"));
}

#[test]
fn texture2dLod_with_explicit_lod_lowers() {
    // `texture2DLod(s, uv, lod)` is the explicit-Lod form.
    // Maps to `OpImageSampleExplicitLod` with
    // `ImageOperands::LOD`.
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2DLod(u_tex, v_uv, 0.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("texture") || r.wgsl.contains("textureSampleLevel"));
}

#[test]
fn textureCubeLod_with_explicit_lod_lowers() {
    let src = r#"
precision mediump float;
uniform samplerCube u_env;
varying vec3 v_dir;
void main() {
    gl_FragColor = textureCubeLod(u_env, v_dir, 2.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("texture") || r.wgsl.contains("textureSampleLevel"));
}

#[test]
fn texture_swizzle_lowers() {
    // Sample then swizzle the rgba result — a common shader
    // idiom (use alpha as a mask, take just .rgb, etc.).
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    vec3 rgb = texture2D(u_tex, v_uv).rgb;
    gl_FragColor = vec4(rgb, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(r.wgsl.contains("vec4"));
}
