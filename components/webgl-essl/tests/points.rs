// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::{compile_artifact, compile_linked, link_compiled};

#[test]
fn point_input_is_read_only_and_fragment_only() {
    assert!(
        compile_artifact(
            "void main(){gl_Position=vec4(gl_PointCoord,0.,1.);}",
            Vertex
        )
        .is_err()
    );
    assert!(
        compile_artifact(
            "precision mediump float;void main(){gl_PointCoord=vec2(0.);}",
            Fragment
        )
        .is_err()
    );
    let fs = "precision mediump float; void main(){gl_FragColor=vec4(gl_PointCoord,0.,1.);}";
    let vs = "void main(){gl_Position=vec4(0.,0.,0.,1.);}";
    let linked = link_compiled(
        &compile_artifact(vs, Vertex).unwrap(),
        &compile_artifact(fs, Fragment).unwrap(),
    )
    .unwrap();
    assert!(linked.point_raster);
    assert!(linked.reflection.varyings.is_empty());
    assert!(linked.reflection.uniforms.is_empty());
}

#[test]
fn raster_varying_follows_user_matrix_and_works_in_helpers() {
    let vs =
        "varying mat2 user; void main(){ user=mat2(1.); gl_Position=vec4(1.); gl_PointSize=2.; }";
    let fs = "precision mediump float; varying mat2 user; vec2 coord(){return gl_PointCoord;} void main(){ gl_FragColor=vec4(user*coord(),0.,1.); }";
    let linked = compile_linked(vs, fs).unwrap();
    assert!(linked.point_raster);
    assert_eq!(linked.reflection.varyings.len(), 1);
    for source in [
        &linked.vertex_wgsl,
        &linked.image_vertex_wgsl,
        &linked.fragment_wgsl,
    ] {
        assert!(source.contains("@location(2)"), "{source}");
    }
    let plain = compile_linked(
        "void main(){gl_Position=vec4(1.);}",
        "void main(){gl_FragColor=vec4(1.);}",
    )
    .unwrap();
    assert!(!plain.point_raster);
    assert!(!plain.vertex_wgsl.contains("point_inv_width"));
}
