// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use webgl_essl::{compile_artifact, validate::ShaderStage::Fragment};

#[test]
fn declarators_share_the_surrounding_scope_in_initializer_order() {
    let source = r#"
        precision mediump float;
        float bump(float n) { return n + 1.0; }
        void main() {
            float shade = 1.0;
            {
                float shade = bump(shade), green = bump(shade);
                gl_FragColor = vec4(shade, green, 0.0, 1.0);
            }
            float red = shade, blue = bump(red);
            gl_FragColor += vec4(red, 0.0, blue, 0.0);
        }
    "#;
    compile_artifact(source, Fragment).unwrap();
    for body in [
        "float first = later, later = 1.0;",
        "float first = first, later = 1.0;",
        "float first = 1.0, first = 2.0;",
        "float first = 1.0, later; float later;",
        "float first = 1.0,;",
    ] {
        let source = format!("precision mediump float; void main() {{ {body} }}");
        assert!(compile_artifact(&source, Fragment).is_err(), "{body}");
    }
}

#[test]
fn each_local_array_uses_its_own_checked_length_and_storage() {
    let source = r#"
        precision mediump float;
        void main() {
            const int base = 1, slots = base + 1;
            float red = 0.25, samples[slots], green[1];
            mat2 layers[2], spare[1];
            samples[1] = red;
            green[0] = samples[1];
            layers[1][0] = vec2(samples[1], green[0]);
            layers[1][0][1] += green[0];
            spare[0] = layers[1];
            gl_FragColor = vec4(spare[0][0], red, 1.0);
        }
    "#;
    compile_artifact(source, Fragment).unwrap();
    for changed in [
        source.replace("green[0] = samples[1];", "green[1] = samples[1];"),
        source.replace("green[0] = samples[1];", "green[base] = samples[1];"),
        source.replace("green[1];", "green[0];"),
        source.replace("slots = base + 1", "slots = base - 2"),
        source.replace("const int base", "int base"),
    ] {
        assert!(compile_artifact(&changed, Fragment).is_err(), "{changed}");
    }

    let before = "precision mediump float; void main() { float a[2], b[2]; a = b; }";
    assert!(compile_artifact(before, Fragment).is_err());
    let after = format!("#version 300 es\n{before}");
    compile_artifact(&after, Fragment).unwrap();
    assert!(compile_artifact(&after.replace("b[2]", "b[3]"), Fragment).is_err());
}

#[test]
fn only_essl300_accepts_multiple_loop_initializers() {
    let body = r#"
        precision mediump float;
        out vec4 color;
        void main() {
            float value = 0.0;
            for (int i = 0, end = i + 2; i < end; ++i) {
                value += float(end);
            }
            color = vec4(value);
        }
    "#;
    let source = format!("#version 300 es\n{body}");
    compile_artifact(&source, Fragment).unwrap();
    let leaked = source.replace("vec4(value)", "vec4(value + float(end))");
    let redeclared = source.replace("value += float(end);", "int end = 3; value += float(end);");
    for changed in [leaked, redeclared] {
        assert!(compile_artifact(&changed, Fragment).is_err());
    }
    // Make all other syntax legal in ESSL 1.00.
    let essl_100 = body
        .replace("out vec4 color;", "")
        .replace("color =", "gl_FragColor =");
    assert!(compile_artifact(&essl_100, Fragment).is_err());
    let single = essl_100.replace(", end = i + 2", "").replace("end", "2");
    compile_artifact(&single, Fragment).unwrap();
}
