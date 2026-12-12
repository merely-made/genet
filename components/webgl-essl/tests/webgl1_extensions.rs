// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::{ShaderStage, StageLocationLimits};
use webgl_essl::{CompiledShader, ShaderExtensions, compile_artifact_with_extensions};

fn compile(source: &str, enabled: bool) -> Result<CompiledShader, webgl_essl::CompileError> {
    compile_artifact_with_extensions(
        source,
        ShaderStage::Fragment,
        StageLocationLimits {
            fragment_outputs: 4,
            ..Default::default()
        },
        None,
        ShaderExtensions {
            ext_draw_buffers: enabled,
            ext_shader_texture_lod: enabled,
            ..Default::default()
        },
    )
}

const MRT: &str = "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\n";

#[test]
fn draw_buffers_context_and_directive_are_distinct() {
    let source = format!("{MRT}void main() {{gl_FragData[3]=vec4(1.);}}");
    assert!(compile(&source, false).is_err());
    assert!(
        compile(&source, true)
            .unwrap()
            .wgsl()
            .contains("@location(3)")
    );
    let macro_only = "#ifndef GL_EXT_draw_buffers\n#error missing\n#endif\nprecision mediump float;\n\
                      void main(){gl_FragColor=vec4(float(gl_MaxDrawBuffers));}";
    let compiled = compile(macro_only, true).unwrap();
    assert!(!compiled.wgsl().contains("@location(1)"));
    assert!(compile("void main(){gl_FragData[1]=vec4(1.);}", true).is_err());
    assert!(
        compile(
            "#version 300 es\n#extension GL_EXT_draw_buffers : require\nvoid main(){}",
            true
        )
        .is_err()
    );
}

#[test]
fn draw_buffers_preserve_loop_indices_and_export_on_early_return() {
    for body in [
        "for(int i=0; i<gl_MaxDrawBuffers; ++i){gl_FragData[i]=vec4(float(i));}",
        "gl_FragColor=vec4(1.); if(gl_FragCoord.x>0.)return; gl_FragColor.r=0.;",
        "gl_FragData[gl_MaxDrawBuffers - 1].rg=vec2(1.);",
    ] {
        let shader = compile(&format!("{MRT}void main(){{{body}}}"), true).unwrap();
        assert!(shader.wgsl().contains("@location(3)"), "{body}");
    }
}

#[test]
fn draw_buffers_reject_out_of_range_and_conflicting_writes() {
    for body in [
        "gl_FragData[gl_MaxDrawBuffers]=vec4(1.);",
        "const int n=3; gl_FragData[n+1]=vec4(1.);",
        "gl_FragData[-1]=vec4(1.);",
        "gl_FragData[0]=vec4(1.);gl_FragColor.r=1.;",
        "gl_FragData[int(gl_FragCoord.x)]=vec4(1.);",
    ] {
        assert!(
            compile(&format!("{MRT}void main(){{{body}}}"), true).is_err(),
            "{body}"
        );
    }
}

#[test]
fn explicit_texture_levels_and_gradients_require_both_gates() {
    for call in [
        "texture2DLodEXT(s,vec2(0.),1.)",
        "texture2DProjLodEXT(s,vec3(1.),1.)",
        "texture2DProjLodEXT(s,vec4(1.),1.)",
        "textureCubeLodEXT(c,vec3(1.),1.)",
        "texture2DGradEXT(s,vec2(0.),vec2(1.),vec2(1.))",
        "texture2DProjGradEXT(s,vec3(1.),vec2(1.),vec2(1.))",
        "texture2DProjGradEXT(s,vec4(1.),vec2(1.),vec2(1.))",
        "textureCubeGradEXT(c,vec3(1.),vec3(1.),vec3(1.))",
    ] {
        let body = format!(
            "precision mediump float; uniform sampler2D s; uniform samplerCube c;
                            void main(){{gl_FragColor={call};}}"
        );
        let source = format!("#extension GL_EXT_shader_texture_lod : require\n{body}");
        assert!(compile(&source, false).is_err());
        assert!(compile(&body, true).is_err());
        let shader = compile(&source, true).unwrap();
        let op = if call.contains("Grad") {
            "textureSampleGrad"
        } else {
            "textureSampleLevel"
        };
        assert!(shader.wgsl().contains(op), "{}", shader.wgsl());
    }
}

#[test]
fn invariant_declarations_are_not_static_color_writes() {
    let decl = "precision mediump float; invariant gl_FragColor; invariant gl_FragData;";
    for header in ["", MRT] {
        let shader = format!("{header}{decl} void main(){{gl_FragColor=vec4(1.);}}");
        assert!(compile(&shader, true).is_ok());
        let mixed =
            format!("{header}{decl} void main(){{gl_FragColor=vec4(0.);gl_FragData[0]=vec4(1.);}}");
        assert!(compile(&mixed, true).is_err());
    }
    assert!(compile("invariant gl_NotAnOutput; void main(){}", true).is_err());
    assert!(
        compile(
            "#version 300 es\ninvariant gl_FragData; void main(){}",
            true
        )
        .is_err()
    );
}
