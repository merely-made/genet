use webgl_essl::compile;
use webgl_essl::validate::ShaderStage;
use webgl_wgpu::{CANONICAL_TRIANGLE_FRAGMENT_SHADER, CANONICAL_TRIANGLE_VERTEX_SHADER};

#[test]
fn canonical_triangle_vertex_round_trips_through_webgl_essl() {
    let r = compile(CANONICAL_TRIANGLE_VERTEX_SHADER, ShaderStage::Vertex).expect("vertex compile");
    assert!(
        r.wgsl.contains("@location(0)"),
        "missing attribute location: {}",
        r.wgsl
    );
    assert!(
        r.wgsl.contains("@builtin(position)"),
        "missing BuiltIn::Position: {}",
        r.wgsl
    );
    assert!(
        r.info_log.is_empty(),
        "vertex info_log nonempty: {}",
        r.info_log
    );
}

#[test]
fn canonical_triangle_fragment_round_trips_through_webgl_essl() {
    let r = compile(CANONICAL_TRIANGLE_FRAGMENT_SHADER, ShaderStage::Fragment)
        .expect("fragment compile");
    assert!(
        r.wgsl.contains("@location(0)"),
        "missing output location: {}",
        r.wgsl
    );
    assert!(
        r.info_log.is_empty(),
        "fragment info_log nonempty: {}",
        r.info_log
    );
}

#[test]
fn webgl_essl_accepts_varying_vec3_color_passthrough_vertex_shader() {
    let src = r#"
attribute vec2 a_position;
attribute vec3 a_color;
varying vec3 v_color;
void main() {
    v_color = a_color;
    gl_Position = vec4(a_position, 0.0, 1.0);
}
"#;
    let r = compile(src, ShaderStage::Vertex).expect("compile");
    assert!(r.wgsl.contains("@location(0)"));
    assert!(r.wgsl.contains("@location(1)"));
}

#[test]
fn webgl_essl_accepts_uniform_tinted_fragment_shader() {
    let src = r#"
precision mediump float;
uniform vec4 u_tint;
varying vec3 v_color;
void main() {
    gl_FragColor = vec4(v_color, 1.0) * u_tint;
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(
        r.wgsl.contains("@group(0)"),
        "expected group decoration: {}",
        r.wgsl
    );
    assert!(
        r.wgsl.contains("@binding(0)"),
        "expected binding decoration: {}",
        r.wgsl
    );
}

#[test]
fn webgl_essl_accepts_sampler2d_textured_fragment_shader() {
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv);
}
"#;
    let r = compile(src, ShaderStage::Fragment).expect("compile");
    assert!(
        r.wgsl.contains("@binding(1)"),
        "expected sampler binding: {}",
        r.wgsl
    );
}

#[test]
fn webgl_essl_info_log_carries_line_number_for_failed_compile() {
    let src = "void main() {\n    discard;\n    gl_Position = vec4(0.0);\n}\n";
    let err = compile(src, ShaderStage::Vertex).unwrap_err();
    use webgl_essl::CompileError;
    match err {
        CompileError::Validate(r) => {
            assert!(
                r.info_log.contains("ERROR: 0:2:"),
                "expected line-2 info_log, got: {}",
                r.info_log
            );
        },
        other => panic!("expected CompileError::Validate, got {other:?}"),
    }
}

fn integrated_compile(source: &str, stage: ShaderStage) -> Result<String, String> {
    compile(source, stage)
        .map(|r| r.wgsl)
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn integrated_compile_returns_wgsl_for_canonical_pair() {
    let v =
        integrated_compile(CANONICAL_TRIANGLE_VERTEX_SHADER, ShaderStage::Vertex).expect("vertex");
    let f = integrated_compile(CANONICAL_TRIANGLE_FRAGMENT_SHADER, ShaderStage::Fragment)
        .expect("fragment");
    assert!(v.contains("@vertex"));
    assert!(f.contains("@fragment"));
}

use webgl_essl::ast::TypeKind;
use webgl_essl::parse_source;
use webgl_essl::reflect::reflect;

fn bind_group_layout_from_reflection(
    r: &webgl_essl::reflect::ProgramReflection,
    visibility: wgpu::ShaderStages,
) -> Vec<wgpu::BindGroupLayoutEntry> {
    let mut entries = Vec::new();
    if !r.uniforms.is_empty() {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for s in &r.samplers {
        let view_dim = match s.kind {
            TypeKind::Sampler2D => wgpu::TextureViewDimension::D2,
            TypeKind::SamplerCube => wgpu::TextureViewDimension::Cube,
            other => panic!("unexpected sampler kind {other:?}"),
        };
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: s.image_binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: view_dim,
                multisampled: false,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: s.sampler_binding,
            visibility,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
    }
    entries
}

#[test]
fn reflection_translates_to_uniform_block_bind_group_layout_entry() {
    let src = r#"
precision mediump float;
uniform vec4 u_tint;
uniform float u_amount;
varying vec3 v_color;
void main() {
    gl_FragColor = vec4(v_color, 1.0) * u_tint * u_amount;
}
"#;
    let tu = parse_source(src).unwrap();
    let r = reflect(&tu, ShaderStage::Fragment);
    let entries = bind_group_layout_from_reflection(&r, wgpu::ShaderStages::FRAGMENT);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].binding, 0);
    assert!(matches!(
        entries[0].ty,
        wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            ..
        }
    ));
}

#[test]
fn reflection_translates_to_texture_and_sampler_bind_group_layout_entries() {
    let src = r#"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv);
}
"#;
    let tu = parse_source(src).unwrap();
    let r = reflect(&tu, ShaderStage::Fragment);
    let entries = bind_group_layout_from_reflection(&r, wgpu::ShaderStages::FRAGMENT);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].binding, 1);
    assert!(matches!(
        entries[0].ty,
        wgpu::BindingType::Texture {
            view_dimension: wgpu::TextureViewDimension::D2,
            ..
        }
    ));
    assert_eq!(entries[1].binding, 2);
    assert!(matches!(entries[1].ty, wgpu::BindingType::Sampler(_)));
}

#[test]
fn reflection_full_uniform_plus_two_samplers_pipeline_layout() {
    let src = r#"
precision mediump float;
uniform vec4 u_tint;
uniform sampler2D u_diffuse;
uniform sampler2D u_normal;
varying vec2 v_uv;
void main() {
    gl_FragColor = (texture2D(u_diffuse, v_uv) + texture2D(u_normal, v_uv)) * u_tint;
}
"#;
    let tu = parse_source(src).unwrap();
    let r = reflect(&tu, ShaderStage::Fragment);
    let entries = bind_group_layout_from_reflection(&r, wgpu::ShaderStages::FRAGMENT);
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0].binding, 0);
    assert_eq!(entries[1].binding, 1);
    assert_eq!(entries[2].binding, 2);
    assert_eq!(entries[3].binding, 3);
    assert_eq!(entries[4].binding, 4);
}

#[test]
fn reflection_samplerCube_maps_to_cube_texture_view_dimension() {
    let src = r#"
precision mediump float;
uniform samplerCube u_env;
varying vec3 v_dir;
void main() {
    gl_FragColor = textureCube(u_env, v_dir);
}
"#;
    let tu = parse_source(src).unwrap();
    let r = reflect(&tu, ShaderStage::Fragment);
    let entries = bind_group_layout_from_reflection(&r, wgpu::ShaderStages::FRAGMENT);
    assert_eq!(entries.len(), 2);
    assert!(matches!(
        entries[0].ty,
        wgpu::BindingType::Texture {
            view_dimension: wgpu::TextureViewDimension::Cube,
            ..
        }
    ));
}

#[test]
fn reflection_and_wgsl_agree_on_binding_numbers() {
    let src = r#"
precision mediump float;
uniform vec4 u_tint;
uniform sampler2D u_tex;
varying vec2 v_uv;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv) * u_tint;
}
"#;
    let tu = parse_source(src).unwrap();
    let r = reflect(&tu, ShaderStage::Fragment);
    let wgsl = webgl_essl::compile(src, ShaderStage::Fragment)
        .expect("compile")
        .wgsl;
    assert_eq!(r.samplers[0].image_binding, 1);
    assert!(
        wgsl.contains("@binding(1)"),
        "reflection / wgsl disagree on sampler image binding: {wgsl}"
    );
}
