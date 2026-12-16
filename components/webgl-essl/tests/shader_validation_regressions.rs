/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use webgl_essl::check::TypeDiagnosticKind;
use webgl_essl::validate::{ShaderStage, WebGlDiagnosticKind};
use webgl_essl::{CompileError, compile, compile_linked};

const VERTEX: &str = "void main() { gl_Position = vec4(0., 0., 0., 1.); }";

#[test]
fn webgl_essl100_admits_appendix_a_for_but_not_while_or_do() {
    for (statement, syntax) in [
        ("while (i < 2) { ++i; }", "while"),
        ("do { ++i; } while (i < 2);", "do-while"),
    ] {
        let legacy = format!(
            "precision mediump float; void main() {{
                int i = 0; {statement} gl_FragColor = vec4(float(i));
            }}"
        );
        let error = compile(&legacy, ShaderStage::Fragment).unwrap_err();
        assert!(matches!(
            error,
            CompileError::Validate(diagnostics)
                if diagnostics.errors.iter().any(|diagnostic| diagnostic.kind
                    == WebGlDiagnosticKind::UnsupportedEssl100Loop { syntax })
        ));
        assert!(compile_linked(VERTEX, &legacy).is_err());

        let modern = format!(
            "#version 300 es
            precision mediump float; out vec4 color; void main() {{
                int i = 0; {statement} for (; i < 4; ++i) {{}} color = vec4(float(i));
            }}"
        );
        compile(&modern, ShaderStage::Fragment).expect("ESSL 3.00 loops remain valid");
    }
    compile(
        "precision mediump float; void main() {
            int total = 0; for (int i = 0; i < 2; ++i) { total += i; }
            gl_FragColor = vec4(float(total));
        }",
        ShaderStage::Fragment,
    )
    .expect("portable for loop remains valid");
}

#[test]
fn function_and_for_bodies_share_their_named_scope_but_nested_blocks_do_not() {
    for fragment in [
        "precision mediump float;
         int f(int k) { int k = k + 3; return k; }
         void main() { gl_FragColor = vec4(float(f(100))); }",
        "precision mediump float; void main() {
            int k = 0; for (int i = 0; i < 10; i++) { int i = k + i; }
            gl_FragColor = vec4(float(k));
         }",
    ] {
        let error = compile(fragment, ShaderStage::Fragment).unwrap_err();
        assert!(matches!(
            error,
            CompileError::Check(diagnostics)
                if diagnostics.iter().any(|diagnostic|
                    matches!(diagnostic.kind, TypeDiagnosticKind::RedeclaredLocal { .. }))
        ));
        assert!(compile_linked(VERTEX, fragment).is_err());
    }

    compile(
        "precision mediump float;
         int f(int k) { { int k = k + 3; return k; } }
         void main() {
            int result = 0;
            for (int i = 0; i < 2; ++i) { { int i = i + 1; result += i; } }
            if (result > 0) int result = 100;
            gl_FragColor = vec4(float(f(result)));
         }",
        ShaderStage::Fragment,
    )
    .expect("true nested scopes may shadow enclosing declarations");
    assert!(
        compile(
            "precision mediump float; void main() {
             if (true) int hidden = 1;
             gl_FragColor = vec4(float(hidden));
         }",
            ShaderStage::Fragment,
        )
        .is_err()
    );
}

#[test]
fn legacy_fragment_outputs_are_individually_valid_but_cannot_both_be_written() {
    for output in ["gl_FragColor", "gl_FragData /* comment */ [0]"] {
        let source = format!("precision mediump float; void main() {{ {output} = vec4(1.); }}");
        let linked = compile_linked(VERTEX, &source).unwrap();
        assert_eq!(linked.fragment_wgsl.matches("@location(0)").count(), 1);
    }
    let source = "precision mediump float;
        void unusedHelper() { gl_FragData[0].r = 0.; }
        void main() { gl_FragColor = vec4(1.); }";
    let error = compile(source, ShaderStage::Fragment).unwrap_err();
    assert!(matches!(
        error,
        CompileError::Validate(diagnostics) if diagnostics.errors.iter().any(|diagnostic|
            diagnostic.kind == WebGlDiagnosticKind::MixedLegacyFragmentOutputs)
    ));
    assert!(compile_linked(VERTEX, source).is_err());
}
