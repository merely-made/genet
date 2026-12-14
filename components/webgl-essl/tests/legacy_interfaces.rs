// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::{Fragment, Vertex};
use webgl_essl::validate::WebGlDiagnosticKind;
use webgl_essl::{CompileError, compile_artifact, link_compiled};

#[test]
fn legacy_interfaces_reject_invalid_types_even_when_inactive() {
    for (stage, declaration) in [
        (Vertex, "attribute int i;"),
        (Vertex, "attribute bvec2 flags;"),
        (Vertex, "attribute float f[2];"),
        (Vertex, "attribute vec4 pos[2];"),
        (Vertex, "attribute mat3 basis[1+1];"),
        (Fragment, "varying struct S { int i; } s;"),
        (Vertex, "struct S { vec2 v; }; varying S s;"),
    ] {
        let source = format!("precision mediump float; {declaration} void main() {{}}");
        assert!(
            matches!(
                compile_artifact(&source, stage),
                Err(CompileError::Validate(errors)) if errors.errors.iter().any(|error|
                    matches!(error.kind, WebGlDiagnosticKind::StageLocation { .. })
                )
            ),
            "{declaration}"
        );
    }
    let active = "attribute vec4 pos[2]; void main(){gl_Position = pos[0] + pos[1];}";
    assert!(matches!(
        compile_artifact(active, Vertex),
        Err(CompileError::Validate(errors)) if errors.errors.iter().any(|error|
                    matches!(error.kind, WebGlDiagnosticKind::StageLocation { .. })
                )
    ));
}

#[test]
fn legacy_attributes_and_other_array_storage_classes_still_link() {
    let vs = compile_artifact(
        "attribute vec4 pos; attribute mat4 transform; uniform vec4 u[2];
         varying mediump vec4 values[2];
         void main() { vec4 local[2]; local[0] = u[1]; values[0] = local[0];
                       values[1] = u[0]; gl_Position = transform * pos; }",
        Vertex,
    )
    .unwrap();
    let fs = compile_artifact(
        "precision mediump float; varying vec4 values[2];
         void main() { gl_FragColor = values[0] + values[1]; }",
        Fragment,
    )
    .unwrap();
    let linked = link_compiled(&vs, &fs).unwrap();
    assert_eq!(linked.reflection.varyings[0].array_length, Some(2));
}
