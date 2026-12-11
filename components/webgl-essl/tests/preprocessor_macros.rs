// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::validate::ShaderStage::Vertex;
use webgl_essl::{CompileError, compile_artifact, parse_source};

#[test]
fn macros_rescan_aliases_arguments_and_adjacent_unread_tokens() {
    let source = r#"
        #define VALUE(x) ((x) + (x))
        #define CALL VALUE
        #define JOIN(x,y) vec4(float(CALL(x)), CALL(y), float(CALL(x)), CALL(y))
        #define EMPTY()
        void main() {
            EMPTY();
            gl_Position = JOIN(2, .25);
        }
    "#;
    for version in ["#version 100\n", "#version 300 es\n"] {
        compile_artifact(&format!("{version}{source}"), Vertex).unwrap();
    }
}

#[test]
fn definition_replacement_and_evaluated_identifiers_obey_branch_state() {
    let source = r#"
        #define SYMBOL OTHER
        #define MULTIPLY(a, b) ((a) * (b))
        #if defined(SYMBOL) && MULTIPLY(02, 2) == 4
          #undef SYMBOL
          #define SYMBOL 1
          #define SYMBOL 1
        #elif UNDEFINED_ELIF
          #error wrong branch
        #endif
        #if 1 || UNDEFINED_IGNORED
          #if 0
            #include "unused.glsl"
          #endif
          void main() { gl_Position = vec4(float(SYMBOL * GL_ES)); }
        #endif
    "#;
    compile_artifact(source, Vertex).unwrap();
    let negative = source.replace("1 || UNDEFINED_IGNORED", "1 && UNDEFINED_IGNORED");
    assert!(matches!(
        compile_artifact(&negative, Vertex),
        Err(CompileError::Parse(_))
    ));
}

#[test]
fn continuations_comments_and_line_control_keep_physical_and_logical_positions() {
    let source = concat!(
        "#version 300 es\r\n",
        "#define TW\\\r\nO 2\r\n",
        "#define LINE /* on\r\nseveral lines */ __LINE__\r\n",
        "#define F(X) /* whitespace */ X\r\n",
        "#line (20 + TWO) 7\r\n",
        "#if F(LINE) != 22 || __FILE__ != 7 || __VERSION__ != 300\r\n",
        "#error bad logical source location\r\n",
        "#endif\r\n",
        "// comment continues \\\r\nUNPARSEABLE\r\n",
        "void main() { gl_Position = vec4(float(LINE)); }\r\n",
    );
    compile_artifact(source, Vertex).unwrap();
    let invalid = source.replace("gl_Position = vec4(float(LINE));", "discard;");
    let Err(CompileError::Validate(result)) = compile_artifact(&invalid, Vertex) else {
        panic!("vertex discard must fail validation");
    };
    assert!(result.info_log.contains("ERROR: 7:27:"));
    assert_eq!(result.errors[0].span.unwrap().slice(&invalid), "discard;");
}

#[test]
fn diagnostics_from_expansion_point_into_authored_source() {
    let source = "#define VALUE absent\nvoid main() { gl_Position = vec4(VALUE); }";
    let Err(CompileError::Check(diagnostics)) = compile_artifact(source, Vertex) else {
        panic!("unknown identifier must fail checking");
    };
    assert_eq!(diagnostics[0].span.slice(source), "VALUE");
    let source = "#define VALUE ;\nvoid main() { gl_Position = vec4(VALUE); }";
    let error = parse_source(source).unwrap_err();
    assert_eq!(error.span.slice(source), "VALUE");
}

#[test]
fn active_directives_reject_invalid_macro_use_and_do_not_advertise_extensions() {
    for invalid in [
        "#define GL_UNAVAILABLE 1",
        "#undef __LINE__",
        "#define BAD(x, x) x",
        "#define A 1\n#define A 2",
        "#define A (3 - 2)\n#define A (3- 2)",
        "#include \"something.glsl\"",
        "#extension GL_UNAVAILABLE : require",
        "#line 1 2 3",
        "#define A(x) x\n#if A(1, 2)\n#endif",
        "#define A defined(B)\n#if A\n#endif",
        "#define A defined\n#if A B\n#endif",
        "#if 1\n#else\n#else\n#endif",
        "#define BAD a \\ b\nBAD",
    ] {
        let source = format!("{invalid}\nvoid main() {{ gl_Position = vec4(0.0); }}");
        assert!(
            matches!(
                compile_artifact(&source, Vertex),
                Err(CompileError::Parse(_))
            ),
            "{invalid}"
        );
    }
    let source = concat!(
        "#extension all : disable\n",
        "#extension GL_UNAVAILABLE : enable\n",
        "#ifdef GL_UNAVAILABLE\n#error falsely advertised\n#endif\n",
        "#define UNUSED a \\ b\n",
        "void main() { gl_Position = vec4(0.0); }\n",
    );
    compile_artifact(source, Vertex).unwrap();
    let late = "void main() { gl_Position = vec4(0.0); }\n#extension all : warn\n";
    compile_artifact(late, Vertex).unwrap();
    assert!(matches!(
        compile_artifact(&format!("#version 300 es\n{late}"), Vertex),
        Err(CompileError::Parse(_)),
    ));
    assert!(matches!(
        compile_artifact(&late.replace("warn", "disable"), Vertex),
        Err(CompileError::Parse(_)),
    ));
    let outside =
        "#define NAME defined\nvoid main() { float NAME = 1.0; gl_Position = vec4(NAME); }";
    compile_artifact(outside, Vertex).unwrap();
}
