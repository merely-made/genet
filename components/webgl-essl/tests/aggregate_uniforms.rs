// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::{
    compile_artifact, link_compiled, reflect::UniformStorage, validate::ShaderStage::*,
};

#[test]
fn nested_opaque_and_numeric_leaves_keep_their_gl_paths() {
    let vs = compile_artifact(
        "#version 300 es\nvoid main(){gl_Position=vec4(0.);}",
        Vertex,
    )
    .unwrap();
    let fs = compile_artifact(
        "#version 300 es
        precision highp float;
        struct Material { sampler2D tex[3]; mat2 m[2]; bool enabled; };
        struct Group { Material material[2]; };
        uniform Group g[2];
        out vec4 color;
        const int K = 2;
        float shadowed() { vec2 g = vec2(0.); return g.x; }
        void main(){
            vec2 p = g[K-1].material[0].m[1] * vec2(shadowed());
            color = g[1].material[0].enabled ?
                texture(g[1].material[0].tex[1],p) : vec4(0.);
        }",
        Fragment,
    )
    .unwrap();
    let r = link_compiled(&vs, &fs).unwrap().reflection;
    let leaf = |s: &str| {
        r.active_uniforms
            .iter()
            .find(|u| u.name == s)
            .unwrap_or_else(|| panic!("{s}: {:?}", r.active_uniforms))
    };
    let tex = leaf("g[1].material[0].tex[0]");
    assert_eq!(tex.size, 2);
    assert!(matches!(tex.storage, UniformStorage::Sampler { .. }));
    assert_eq!(
        r.active_uniforms
            .iter()
            .filter(|u| u.name.contains(".tex"))
            .count(),
        1
    );
    let m = leaf("g[1].material[0].m[0]");
    assert_eq!(m.size, 2);
    let UniformStorage::Block {
        byte_offset,
        array_stride: Some(stride),
        matrix_stride: Some(column),
        ..
    } = m.storage
    else {
        panic!("matrix array")
    };
    assert!(stride >= 2 * column);
    let flag = leaf("g[1].material[0].enabled");
    let UniformStorage::Block {
        byte_offset: flag, ..
    } = flag.storage
    else {
        panic!("bool")
    };
    assert!(flag >= byte_offset + 2 * stride || flag < byte_offset);
}

#[test]
fn same_reachable_leaf_does_not_hide_an_interface_mismatch() {
    let vs = compile_artifact(
        "#version 300 es
        struct S { float x[2]; }; uniform S u[2];
        void main(){gl_Position=vec4(u[0].x[0]);}",
        Vertex,
    )
    .unwrap();
    for decl in [
        "float x[2]; }; uniform S u[3];",
        "float x[3]; }; uniform S u[2];",
    ] {
        let fs = compile_artifact(
            &format!(
                "#version 300 es
            precision highp float; struct S {{ {decl}
            out vec4 c; void main(){{c=vec4(u[0].x[0]);}}"
            ),
            Fragment,
        )
        .unwrap();
        assert!(link_compiled(&vs, &fs).is_err());
    }
}
