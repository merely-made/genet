/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{ImageClass, ImageDimension, ScalarKind, TypeInner};
use webgl_essl::ast::{SamplerClass, SamplerDimension, TypeKind};
use webgl_essl::validate::ShaderStage;
use webgl_essl::{
    CompileError, LinkedCompileError, compile_artifact, compile_linked, link_compiled,
};

const VERTEX: &str = "#version 300 es\nvoid main() { gl_Position = vec4(0.0); }";
const GENERATED: &str =
    include_str!("../../../tests/wpt/webgl/tests/js/tests/tex-image-and-sub-image-utils.js");
const FETCH_PAGE: &str = include_str!(
    "../../../tests/wpt/webgl/tests/conformance2/textures/misc/texel-fetch-undefined.html"
);

#[test]
fn pinned_float_3d_and_array_shaders_link_and_keep_texture_dimension() {
    let vertex = js_shader(GENERATED, "simpleTextureVertexShaderES3");
    for (name, kind, dimension, arrayed) in [
        (
            "simple3DTextureFragmentShaderES3",
            TypeKind::Sampler3D,
            ImageDimension::D3,
            false,
        ),
        (
            "simple2DArrayTextureFragmentShaderES3",
            TypeKind::Sampler2DArray,
            ImageDimension::D2,
            true,
        ),
    ] {
        let fragment = js_shader(GENERATED, name);
        let program = compile_linked(&vertex, &fragment).expect(name);
        let vertex_artifact =
            compile_artifact(&vertex, ShaderStage::Vertex).expect("pinned vertex");
        let fragment_artifact = compile_artifact(&fragment, ShaderStage::Fragment).expect(name);
        let retained = link_compiled(&vertex_artifact, &fragment_artifact).expect(name);
        assert_eq!(program.reflection, retained.reflection);
        let sampler = &program.reflection.samplers[0];
        assert_eq!((sampler.name.as_str(), sampler.kind), ("tex", kind));
        assert_eq!((sampler.image_binding, sampler.sampler_binding), (1, 2));
        let module = validate(&program.fragment_wgsl);
        assert!(has_image(
            &module,
            1,
            dimension,
            arrayed,
            ImageClass::Sampled {
                kind: ScalarKind::Float,
                multi: false
            }
        ));
        if arrayed {
            assert!(
                program.fragment_wgsl.contains("floor"),
                "ESSL array layer rounding survived emission"
            );
        }
    }
}

#[test]
fn pinned_integer_sampling_uses_typed_loads_and_linked_sampling_state() {
    let vertex = js_shader(GENERATED, "simpleTextureVertexShaderES3");
    for (name, dimension, arrayed, component) in [
        (
            "simpleUintTextureFragmentShaderES3",
            ImageDimension::D2,
            false,
            ScalarKind::Uint,
        ),
        (
            "simpleIntTextureFragmentShaderES3",
            ImageDimension::D2,
            false,
            ScalarKind::Sint,
        ),
        (
            "simpleCubeMapUintTextureFragmentShaderES3",
            ImageDimension::D2,
            true,
            ScalarKind::Uint,
        ),
        (
            "simpleCubeMapIntTextureFragmentShaderES3",
            ImageDimension::D2,
            true,
            ScalarKind::Sint,
        ),
        (
            "simple3DUintTextureFragmentShaderES3",
            ImageDimension::D3,
            false,
            ScalarKind::Uint,
        ),
        (
            "simple3DIntTextureFragmentShaderES3",
            ImageDimension::D3,
            false,
            ScalarKind::Sint,
        ),
        (
            "simple2DArrayUintTextureFragmentShaderES3",
            ImageDimension::D2,
            true,
            ScalarKind::Uint,
        ),
        (
            "simple2DArrayIntTextureFragmentShaderES3",
            ImageDimension::D2,
            true,
            ScalarKind::Sint,
        ),
    ] {
        let fragment = js_shader(GENERATED, name);
        let linked =
            compile_linked(&vertex, &fragment).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let module = validate(&linked.fragment_wgsl);
        let sampler = &linked.reflection.samplers[0];
        assert!(has_image(
            &module,
            sampler.image_binding,
            dimension,
            arrayed,
            ImageClass::Sampled {
                kind: component,
                multi: false
            }
        ));
        assert!(module.global_variables.iter().any(|(_, global)| {
            global
                .binding
                .as_ref()
                .is_some_and(|slot| slot.binding == sampler.sampler_binding)
                && global.space == naga::AddressSpace::Uniform
        }));
        assert!(
            linked.fragment_wgsl.contains("textureLoad")
                && !linked.fragment_wgsl.contains("textureSample"),
            "{name}: native integer load"
        );
    }
}

#[test]
fn implicit_vertex_integer_sampling_is_shared_with_capture_without_derivatives() {
    let vertex = compile_artifact(
        "#version 300 es\n
        uniform highp usampler2D tex;
        flat out uvec4 picked;
        void main() {
            picked = texture(tex, vec2(0.5));
            gl_Position = vec4(0.0);
        }",
        ShaderStage::Vertex,
    )
    .expect("integer vertex shader");
    let fragment = compile_artifact(
        "#version 300 es\nprecision mediump float;
        out vec4 color; void main() { color = vec4(1.0); }",
        ShaderStage::Fragment,
    )
    .expect("fragment shader");
    let linked = link_compiled(&vertex, &fragment).expect("linked integer vertex");
    let capture = webgl_essl::lower::compile_capture(&vertex, &fragment, &["picked".into()])
        .expect("capture integer vertex");
    for source in [&linked.vertex_wgsl, &capture.wgsl] {
        validate(source);
        assert!(source.contains("textureLoad"));
        assert!(!source.contains("dpdx") && !source.contains("dpdy"));
    }
}

#[test]
fn integer_cube_texture_size_retains_essl_shape() {
    let fragment = "#version 300 es\n
        precision mediump float;
        uniform highp usamplerCube cube;
        out vec4 color;
        void main() {
            ivec2 dimensions = textureSize(cube, 0);
            color = vec4(vec2(dimensions), 0.0, 1.0);
        }";
    let linked = compile_linked(VERTEX, fragment).expect("integer cube size");
    assert!(linked.fragment_wgsl.contains("textureDimensions"));
    validate(&linked.fragment_wgsl);
}

#[test]
fn integer_fetch_dimensions_and_array_layers_use_native_wgsl() {
    let fragment = "#version 300 es\n
        precision mediump float;
        uniform isampler2D signedTex;
        uniform usampler3D volume;
        uniform usampler2DArray layers;
        uniform int level;
        uniform ivec3 position;
        out vec4 color;
        void main() {
            ivec4 one = texelFetch(signedTex, position.xy, level);
            uvec4 two = texelFetch(volume, position, level);
            uvec4 three = texelFetchOffset(layers, position, level, ivec2(1, -1));
            ivec2 a = textureSize(signedTex, level);
            ivec3 b = textureSize(volume, level);
            ivec3 c = textureSize(layers, level);
            color = vec4(one) + vec4(two) + vec4(three) + vec4(ivec3(a, 0) + b + c, 1);
        }";
    let linked = compile_linked(VERTEX, fragment).expect("typed integer textures");
    let module = validate(&linked.fragment_wgsl);
    let expected = [
        (
            TypeKind::ISampler2D,
            ImageDimension::D2,
            false,
            ScalarKind::Sint,
        ),
        (
            TypeKind::USampler3D,
            ImageDimension::D3,
            false,
            ScalarKind::Uint,
        ),
        (
            TypeKind::USampler2DArray,
            ImageDimension::D2,
            true,
            ScalarKind::Uint,
        ),
    ];
    for (sampler, (kind, dim, arrayed, component)) in
        linked.reflection.samplers.iter().zip(expected)
    {
        assert_eq!(sampler.kind, kind);
        assert!(has_image(
            &module,
            sampler.image_binding,
            dim,
            arrayed,
            ImageClass::Sampled {
                kind: component,
                multi: false
            }
        ));
    }
    assert_eq!(linked.reflection.samplers.len(), expected.len());
    assert!(linked.fragment_wgsl.contains("textureLoad"));
    assert!(linked.fragment_wgsl.contains("textureDimensions"));
    assert!(linked.fragment_wgsl.contains("textureNumLayers"));
    assert!(linked.fragment_wgsl.contains("textureNumLevels"));
}

#[test]
fn pinned_fetch_shader_links_with_a_guard_for_webgl_zero() {
    let vertex = html_shader(FETCH_PAGE, "vertex-shader");
    let fragment = html_shader(FETCH_PAGE, "fragment-shader");
    let linked = compile_linked(vertex, fragment).expect("pinned texel-fetch-undefined shaders");
    validate(&linked.fragment_wgsl);
    assert!(linked.fragment_wgsl.contains("textureLoad"));
    assert!(linked.fragment_wgsl.contains("textureDimensions"));
    assert!(linked.fragment_wgsl.contains("if "));
}

#[test]
fn cube_and_array_shadow_comparison_keep_distinct_bindings() {
    let shader = "#version 300 es\n
        precision mediump float;
        uniform highp sampler2DShadow surface;
        uniform highp samplerCubeShadow cube;
        uniform highp sampler2DArrayShadow layers;
        out vec4 color;
        void main() {
            float a = textureLod(surface, vec3(0.25), 0.0);
            float b = texture(cube, vec4(0.25));
            float c = texture(layers, vec4(0.25));
            color = vec4(a, b, c, float(textureSize(cube, 0).x));
        }";
    let linked = compile_linked(VERTEX, shader).expect("native depth sampler comparisons");
    let module = validate(&linked.fragment_wgsl);
    for (sampler, (dim, native_dim, arrayed)) in linked.reflection.samplers.iter().zip([
        (SamplerDimension::D2, ImageDimension::D2, false),
        (SamplerDimension::Cube, ImageDimension::Cube, false),
        (SamplerDimension::D2Array, ImageDimension::D2, true),
    ]) {
        let ty = sampler.kind.sampler_type().unwrap();
        assert_eq!((ty.dimension, ty.class), (dim, SamplerClass::Depth));
        assert!(has_image(
            &module,
            sampler.image_binding,
            native_dim,
            arrayed,
            ImageClass::Depth { multi: false }
        ));
        assert!(module.global_variables.iter().any(|(_, global)| {
            global
                .binding
                .as_ref()
                .is_some_and(|slot| slot.binding == sampler.sampler_binding)
                && matches!(
                    module.types[global.ty].inner,
                    TypeInner::Sampler { comparison: true }
                )
        }));
    }
    assert!(linked.fragment_wgsl.contains("textureSampleCompareLevel"));
    assert!(linked.fragment_wgsl.contains("textureSampleCompare("));
}

#[test]
fn sampler_overload_profiles_and_linked_types_are_enforced() {
    let unversioned = "uniform sampler3D tex; void main() { gl_Position = vec4(0.0); }";
    assert!(matches!(
        compile_artifact(unversioned, ShaderStage::Vertex),
        Err(CompileError::Parse(_))
    ));
    let versioned =
        |body| format!("#version 300 es\nvoid main() {{ gl_Position = vec4({body}); }}");
    for (kind, call) in [
        ("sampler2D", "texture2D(tex, vec2(0.0))"),
        ("sampler3D", "texture(tex, vec2(0.0))"),
        ("samplerCube", "texelFetch(tex, ivec3(0), 0)"),
        ("sampler2DShadow", "texelFetch(tex, ivec2(0), 0)"),
        ("sampler2D", "texelFetch(tex, vec2(0.0), 0)"),
    ] {
        let shader =
            versioned(call).replace("void main()", &format!("uniform {kind} tex; void main()"));
        assert!(
            matches!(
                compile_artifact(&shader, ShaderStage::Vertex),
                Err(CompileError::Check(_))
            ),
            "{shader}"
        );
    }
    let vertex = "#version 300 es\nuniform sampler2D tex; void main() { gl_Position = vec4(textureSize(tex, 0), 0, 1); }";
    let fragment =
        "#version 300 es\nprecision mediump float; uniform usampler2D tex; out vec4 color;
        void main() { color = vec4(texelFetch(tex, ivec2(0), 0)); }";
    assert!(matches!(
        compile_linked(vertex, fragment),
        Err(LinkedCompileError::Link(_))
    ));
}

#[test]
fn dynamic_fetch_offsets_and_nonzero_shadow_lod_do_not_silently_lower() {
    let variable_offset = "#version 300 es\n
        uniform sampler2D tex;
        uniform ivec2 offset;
        void main() { gl_Position = texelFetchOffset(tex, ivec2(0), 0, offset); }";
    assert!(matches!(
        compile_artifact(variable_offset, ShaderStage::Vertex),
        Err(CompileError::Validate(_))
    ));
    let shadow_lod = "#version 300 es\n
        uniform sampler2DShadow tex;
        void main() { gl_Position = vec4(textureLod(tex, vec3(0.25), 1.0)); }";
    let Err(CompileError::Lower(error)) = compile_artifact(shadow_lod, ShaderStage::Vertex) else {
        panic!("nonzero shadow LOD must not silently sample level zero");
    };
    assert!(format!("{error:?}").contains("comparison supports only level zero"));
}

#[test]
fn native_projection_bias_and_gradient_handle_the_declared_dimension() {
    let fragment = "#version 300 es\n
        precision mediump float;
        uniform sampler2D planar;
        uniform sampler3D volume;
        uniform sampler2DArray layers;
        uniform samplerCube cube;
        uniform vec4 uvwq;
        out vec4 color;
        void main() {
            color = textureProj(planar, uvwq) + textureProjLod(volume, uvwq, 2.0)
                + textureGrad(volume, uvwq.xyz, vec3(0.1), vec3(0.2))
                + textureGrad(layers, uvwq.xyz, vec2(0.1), vec2(0.2))
                + texture(cube, uvwq.xyz, 1.0);
        }";
    let program = compile_linked(VERTEX, fragment).expect("native texture sampling variants");
    validate(&program.fragment_wgsl);
    for operation in [
        "textureSample(",
        "textureSampleLevel",
        "textureSampleGrad",
        "textureSampleBias",
    ] {
        assert!(
            program.fragment_wgsl.contains(operation),
            "expected {operation}"
        );
    }
}

fn js_shader(contents: &str, name: &str) -> String {
    contents
        .split_once(&format!("var {name} = ["))
        .unwrap()
        .1
        .split_once("].join(")
        .unwrap()
        .0
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix('\'')?
                .split_once('\'')
                .map(|(source, _)| source)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn html_shader<'a>(contents: &'a str, id: &str) -> &'a str {
    contents
        .split_once(&format!("id=\"{id}\""))
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0
        .trim()
}

fn validate(source: &str) -> naga::Module {
    let module = naga::front::wgsl::parse_str(source).expect("parse emitted WGSL");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("validate emitted WGSL");
    module
}

fn has_image(
    module: &naga::Module,
    binding: u32,
    dim: ImageDimension,
    arrayed: bool,
    class: ImageClass,
) -> bool {
    let expected = TypeInner::Image {
        dim,
        arrayed,
        class,
    };
    module.global_variables.iter().any(|(_, global)| {
        global
            .binding
            .as_ref()
            .is_some_and(|slot| slot.group == 0 && slot.binding == binding)
            && module.types[global.ty].inner == expected
    })
}

#[test]
fn float_size_table_is_private_and_shared_with_vertex_capture() {
    let vertex = compile_artifact(
        "#version 300 es
        uniform highp sampler3D source;
        uniform int mip;
        out vec3 capturedSize;
        void main() {
            capturedSize = vec3(textureSize(source, mip));
            gl_Position = vec4(0.0, 0.0, 0.0, 1.0);
        }",
        ShaderStage::Vertex,
    )
    .expect("vertex texture size");
    let fragment = compile_artifact(
        "#version 300 es
        precision highp float;
        uniform highp sampler2D image;
        uniform int mip;
        out vec4 color;
        void main() {
            color = texture(image, vec2(0.5)) + vec4(vec2(textureSize(image, mip)), 0.0, 0.0);
        }",
        ShaderStage::Fragment,
    )
    .expect("fragment texture size and sample");
    let linked = link_compiled(&vertex, &fragment).expect("link texture sizes");
    let capture = webgl_essl::lower::compile_capture(&vertex, &fragment, &["capturedSize".into()])
        .expect("capture texture size");
    let table = linked
        .reflection
        .mip_sizes
        .as_ref()
        .expect("private extent table");
    assert_eq!(table.samplers, [0, 1]);
    assert_eq!(linked.reflection.active_uniforms.len(), 3);
    for source in [&linked.vertex_wgsl, &linked.fragment_wgsl, &capture.wgsl] {
        let module = validate(source);
        assert!(!source.contains("textureDimensions"));
        assert!(module.global_variables.iter().any(|(_, global)| {
            global.space == naga::AddressSpace::Uniform
                && global
                    .binding
                    .as_ref()
                    .is_some_and(|slot| slot.group == 0 && slot.binding == table.binding)
        }));
    }
    assert!(linked.fragment_wgsl.contains("textureSample("));
}
