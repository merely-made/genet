// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::fs;
use std::process::Command;

use serde_json::{Value, json};

/// Exercises discovery, both polarities, GPU capture, result export and the
/// conformance join on the same small set of documents.
#[test]
#[ignore = "requires a GPU adapter for Livery reftests"]
fn authored_references_determine_cli_and_report_counts() {
    let dir = std::env::temp_dir().join(format!("genet-wpt-scoring-{}", std::process::id()));
    let root = dir.join("tests");
    let cases = root.join("cases");
    fs::create_dir_all(&cases).unwrap();
    fs::create_dir_all(dir.join("meta")).unwrap();
    let paint = |rgb: u8| {
        format!(
            "<style>html,body{{margin:0}}div{{width:16px;height:16px;background:rgb({rgb},{rgb},{rgb})}}</style><div></div>"
        )
    };
    let links = |refs: &[(&str, &str)]| {
        refs.iter()
            .map(|(name, rel)| {
                let rel = if *rel == "==" { "match" } else { "mismatch" };
                format!("<link href='{name}.html' rel='{rel}'>")
            })
            .collect::<String>()
    };
    let plain = paint(100);
    let plus_one = paint(101);
    for (name, body) in [
        ("plain", plain.clone()),
        ("different", paint(230)),
        ("plus-one", plus_one),
    ] {
        fs::write(cases.join(format!("{name}.html")), body).unwrap();
    }
    let mut manifest = serde_json::Map::new();
    let mut add = |name: &str, head: &str, body: &str, refs: &[(&str, &str)], extras: Value| {
        let url = format!("/cases/{name}.html");
        fs::write(
            cases.join(format!("{name}.html")),
            format!("{head}{}{body}", links(refs)),
        )
        .unwrap();
        let refs = refs
            .iter()
            .map(|(target, rel)| json!([format!("/cases/{target}.html"), rel]))
            .collect::<Vec<_>>();
        manifest.insert(format!("{name}.html"), json!(["sha", [url, refs, extras]]));
    };
    add(
        "alt-second",
        "",
        &plain,
        &[("different", "=="), ("plain", "==")],
        json!({}),
    );
    add(
        "alt-first",
        "",
        &plain,
        &[("plain", "=="), ("different", "==")],
        json!({}),
    );
    add(
        "bad-negative",
        "",
        &plain,
        &[("different", "!="), ("plain", "!=")],
        json!({}),
    );
    add("tail", "", &plain, &[("different", "==")], json!({}));
    add("direct", "", &plain, &[("tail", "==")], json!({}));
    add(
        "handler",
        "",
        &format!("<body onload='document.body.remove()'>{plain}"),
        &[("plain", "==")],
        json!({}),
    );
    add(
        "wait",
        "<html class='ready reftest-wait'>",
        &plain,
        &[("plain", "==")],
        json!({}),
    );
    add("wait-reference", "", &plain, &[("wait", "==")], json!({}));
    add("tolerance", "", &plain, &[("plus-one", "==")], json!({}));
    add(
        "strict-negative",
        "",
        &plain,
        &[("plus-one", "!=")],
        json!({}),
    );
    let fuzzy = |name: &str| json!({"fuzzy":[[[format!("/cases/{name}.html"),"/cases/plus-one.html","=="],[[0,1],[0,256]]]]});
    let meta = "<meta name='fuzzy' content='plus-one.html:0-1;0-256'>";
    add(
        "keyed",
        meta,
        &plain,
        &[("different", "=="), ("plus-one", "==")],
        fuzzy("keyed"),
    );
    add(
        "projection",
        meta,
        &plain,
        &[("plus-one", "=="), ("plain", "!=")],
        fuzzy("projection"),
    );
    fs::write(
        dir.join("meta/MANIFEST.json"),
        serde_json::to_vec(&json!({
            "version":9, "url_base":"/", "items":{"reftest":{"cases":manifest}}
        }))
        .unwrap(),
    )
    .unwrap();
    let binary = env!("CARGO_BIN_EXE_genet-wpt");
    let results = dir.join("results.json");
    let report = dir.join("report.json");
    let run = Command::new(binary)
        .args(["reftest", "cases", "--tests-root"])
        .arg(&root)
        .arg("--write-expectations")
        .arg(&results)
        .arg("-v")
        .output()
        .unwrap();
    assert_eq!(
        run.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let result: Value = serde_json::from_slice(&fs::read(results.clone()).unwrap()).unwrap();
    let test = |name: &str| &result["tests"][format!("cases/{name}.html")];
    for name in [
        "alt-second",
        "alt-first",
        "direct",
        "strict-negative",
        "keyed",
    ] {
        assert_eq!(test(name)["status"], "pass", "{name}");
    }
    for name in ["bad-negative", "tail", "tolerance", "projection"] {
        assert_eq!(test(name)["status"], "fail", "{name}");
    }
    for name in ["handler", "wait", "wait-reference"] {
        assert_eq!(test(name)["reason"], "needs-script", "{name}");
    }
    assert_eq!(test("alt-second")["reftest_diagnostics"]["compared"], 2);
    assert_eq!(
        test("tolerance")["reftest_diagnostics"]["gpu_tolerance_pass"],
        true
    );
    assert_eq!(
        test("strict-negative")["reftest_diagnostics"]["gpu_tolerance_pass"],
        false
    );
    assert_eq!(
        test("projection")["reftest_diagnostics"]["wptrunner_projection_pass"],
        true
    );
    let harness_results = dir.join("testharness.json");
    fs::create_dir_all(root.join("resources")).unwrap();
    fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/wpt/tests/resources/testharness.js"),
        root.join("resources/testharness.js"),
    )
    .unwrap();
    let harness = Command::new(binary)
        .args(["testharness", "cases", "--in-process", "--tests-root"])
        .arg(&root)
        .arg("--write-expectations")
        .arg(&harness_results)
        .output()
        .unwrap();
    assert!(
        harness.status.success(),
        "{}",
        String::from_utf8_lossy(&harness.stderr)
    );
    let joined = Command::new(binary)
        .args(["conformance", "cases", "--tests-root"])
        .arg(&root)
        .arg("--testharness-results")
        .arg(&harness_results)
        .arg("--reftest-results")
        .arg(&results)
        .arg("--write-conformance")
        .arg(&report)
        .output()
        .unwrap();
    assert!(
        joined.status.success(),
        "{}",
        String::from_utf8_lossy(&joined.stderr)
    );
    let report: Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!(
        report["reftest"]["statuses"],
        json!({"pass":5,"fail":4,"skip":3,"error":0,"no_results":0})
    );
    assert_eq!(
        report["reftest"]["reftest_diagnostics"]["gpu_tolerance_disagreements"],
        2
    );
    assert_eq!(
        report["reftest"]["reftest_diagnostics"]["wptrunner_projection_disagreements"],
        1
    );
    fs::remove_dir_all(dir).unwrap();
}
