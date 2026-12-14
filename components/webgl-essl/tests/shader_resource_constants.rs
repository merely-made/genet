// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::{ShaderStage, StageLocationLimits, UniformVectorLimits};
use webgl_essl::{
    CompileError, ContextShaderLimits, LinkedCompileError, ShaderExtensions, TextureUnitLimits,
    compile_artifact_for_context, link_compiled,
};

fn limits() -> ContextShaderLimits {
    ContextShaderLimits {
        locations: StageLocationLimits {
            vertex_attributes: 13,
            fragment_outputs: 2,
        },
        uniforms: UniformVectorLimits {
            vertex: 128,
            fragment: 32,
        },
        varying_vectors: 5,
        textures: TextureUnitLimits {
            vertex: 2,
            fragment: 3,
            combined: 4,
        },
        max_token_bytes: 1024,
    }
}

#[test]
fn context_limits_are_typed_constants_in_the_versions_that_declare_them() {
    use ShaderStage::{Fragment, Vertex};
    for version in ["", "#version 300 es\n"] {
        for stage in [Vertex, Fragment] {
            let output = match stage {
                Vertex => "gl_Position",
                Fragment if version.is_empty() => "gl_FragColor",
                Fragment => "color",
            };
            let decl = if output == "color" {
                "out vec4 color;"
            } else {
                ""
            };
            let varying = if version.is_empty() {
                "+ gl_MaxVaryingVectors"
            } else {
                ""
            };
            let shader = format!(
                "{version}precision highp float; {decl}
                 const int n = gl_MaxVertexAttribs + gl_MaxVertexTextureImageUnits
                       + gl_MaxTextureImageUnits + gl_MaxCombinedTextureImageUnits {varying};
                 void main() {{ float values[n - 20]; values[0] = float(n); {output} = vec4(values[0]); }}"
            );
            let compile = |src: &str| {
                compile_artifact_for_context(src, stage, limits(), ShaderExtensions::default())
            };
            let numeric = shader
                .replace("gl_MaxVertexAttribs", "13")
                .replace("gl_MaxVertexTextureImageUnits", "2")
                .replace("gl_MaxTextureImageUnits", "3")
                .replace("gl_MaxCombinedTextureImageUnits", "4")
                .replace("gl_MaxVaryingVectors", "5");
            let link = |source: &str| {
                let source = compile(source).unwrap();
                let other = match stage {
                    Vertex if version.is_empty() => {
                        "precision highp float; void main() { gl_FragColor=vec4(1.); }".into()
                    },
                    Vertex => format!(
                        "{version}precision highp float; out vec4 color; void main() {{ color=vec4(1.); }}"
                    ),
                    Fragment => format!("{version}void main() {{ gl_Position=vec4(1.); }}"),
                };
                let other_stage = if stage == Vertex { Fragment } else { Vertex };
                let other = compile_artifact_for_context(
                    &other,
                    other_stage,
                    limits(),
                    ShaderExtensions::default(),
                )
                .unwrap();
                match stage {
                    Vertex => link_compiled(&source, &other).unwrap().vertex_wgsl,
                    Fragment => link_compiled(&other, &source).unwrap().fragment_wgsl,
                }
            };
            assert_eq!(link(&shader), link(&numeric));
            let readonly = shader.replace("values[0] =", "gl_MaxVertexAttribs = 1; values[0] =");
            assert!(matches!(compile(&readonly), Err(CompileError::Validate(_))));
            if !version.is_empty() {
                let wrong_version = shader.replace("n - 20", "gl_MaxVaryingVectors");
                assert!(matches!(
                    compile(&wrong_version),
                    Err(CompileError::Check(_))
                ));
            }
        }
    }
}

#[test]
fn active_samplers_obey_stage_and_linked_budgets() {
    use ShaderStage::{Fragment, Vertex};
    let vertex = "#version 300 es
        uniform sampler2D shared_a;
        uniform sampler2D b;
        void main() { gl_Position = texture(shared_a,vec2(0.)) + texture(b,vec2(0.)); }";
    let fragment = "#version 300 es
        precision highp float;
        uniform sampler2D shared_a;
        uniform sampler2D c;
        uniform sampler2D d;
        uniform sampler2D unused;
        out vec4 color;
        void main() { color = texture(shared_a,vec2(0.)) + texture(c,vec2(0.)); }";
    let compile = |src: &str, stage| {
        compile_artifact_for_context(src, stage, limits(), ShaderExtensions::default()).unwrap()
    };
    let vs = compile(vertex, Vertex);
    let fs = compile(fragment, Fragment);
    assert!(link_compiled(&vs, &fs).is_ok());
    let fs = compile(
        &fragment.replace(
            "texture(c,vec2(0.));",
            "texture(c,vec2(0.)) + texture(d,vec2(0.));",
        ),
        Fragment,
    );
    assert!(
        matches!(link_compiled(&vs, &fs), Err(LinkedCompileError::Link(msg)) if msg.contains("combined active samplers use 5 image units"))
    );
    let vs = compile(
        &vertex
            .replace(
                "uniform sampler2D b;",
                "uniform sampler2D b; uniform sampler2D c;",
            )
            .replace(
                "texture(b,vec2(0.));",
                "texture(b,vec2(0.)) + texture(c,vec2(0.));",
            ),
        Vertex,
    );
    assert!(
        matches!(link_compiled(&vs, &fs), Err(LinkedCompileError::Link(msg)) if msg.contains("vertex active samplers use 3 image units"))
    );
}

#[test]
fn token_limit_is_context_owned_and_applied_to_expanded_tokens() {
    let compile = |source: &str, max_token_bytes| {
        compile_artifact_for_context(
            source,
            ShaderStage::Vertex,
            ContextShaderLimits {
                max_token_bytes,
                ..limits()
            },
            ShaderExtensions::default(),
        )
    };
    for limit in [256, 1024] {
        let name = "v".repeat(limit);
        let source = format!(
            "#define NAME {name}\n/*{name}long*/\nattribute vec4 NAME; void main() {{ gl_Position = NAME; }}"
        );
        compile(&source, limit).unwrap();
        let too_long = source.replacen(&name, &format!("{name}x"), 1);
        let Err(CompileError::Parse(error)) = compile(&too_long, limit) else {
            panic!("expected token limit error");
        };
        assert_eq!(error.kind, webgl_essl::ErrorKind::TokenTooLong { limit });
        assert!(
            error
                .display(&too_long)
                .to_string()
                .contains(&limit.to_string())
        );
        if limit == 256 {
            compile(&too_long, 1024).unwrap();
        }
    }
}

#[test]
fn macro_definitions_use_the_context_limit_before_expansion() {
    for (version, limit) in [("", 256), ("", 1024), ("#version 300 es\n", 1024)] {
        let compile = |source: &str, stage| {
            compile_artifact_for_context(
                source,
                stage,
                ContextShaderLimits {
                    max_token_bytes: limit,
                    ..limits()
                },
                ShaderExtensions::default(),
            )
        };
        let fragment = compile(
            &format!("{version}precision mediump float; void main() {{}}"),
            ShaderStage::Fragment,
        )
        .unwrap();
        for directive in [
            "#define $ 1",
            "#define UNUSED $",
            "#define MASK(x) $ + x\n#undef MASK",
            "#define ARG($) 1",
            "#define F(x) x\n#define BODY F($)",
        ] {
            let shader = |n| {
                format!(
                    "{version}{}\nvoid main() {{ gl_Position=vec4(1.); }}",
                    directive.replace('$', &"x".repeat(n))
                )
            };
            let vertex = compile(&shader(limit), ShaderStage::Vertex).unwrap();
            link_compiled(&vertex, &fragment).unwrap();
            let source = shader(limit + 1);
            let Err(CompileError::Parse(err)) = compile(&source, ShaderStage::Vertex) else {
                panic!("accepted oversized definition: {directive} at {limit}");
            };
            assert_eq!(err.kind, webgl_essl::ErrorKind::TokenTooLong { limit });
            assert_eq!(&source[err.span.start..err.span.end], "x".repeat(limit + 1));
        }
        let long = "x".repeat(limit + 1);
        let inactive = format!(
            "{version}#if 0\n#define UNUSED {long}\n#endif\n#define VALUE 1. /* {long} */\n\
             void main() {{ gl_Position = vec4(VALUE); }}"
        );
        compile(&inactive, ShaderStage::Vertex).unwrap();
    }
}
