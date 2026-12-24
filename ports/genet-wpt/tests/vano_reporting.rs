use std::{path::PathBuf, process::Command};

#[test]
fn isolated_workers_report_real_harness_results_on_both_engines() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/wpt/tests");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reporting.html");
    for engine in ["boa", "nova"] {
        for gc in [true, false] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_genet-wpt"));
            command
                .args(["testharness-one", "reporting.html", "--engine", engine])
                .arg("--test-path")
                .arg(&fixture)
                .arg("--tests-root")
                .arg(&root);
            if !gc {
                command.arg("--no-harness-gc");
            }
            let output = command.output().expect("spawn WPT worker");
            assert!(output.status.success(), "worker failed: {engine}, GC={gc}");
            let stdout = String::from_utf8(output.stdout).expect("worker output UTF-8");
            let result = stdout
                .lines()
                .find_map(|line| line.strip_prefix("__thresult "))
                .unwrap_or_else(|| panic!("missing worker result: {stdout}"));
            let result: serde_json::Value = serde_json::from_str(result).unwrap();
            assert_eq!(result["status"], "pass", "{engine}, GC={gc}: {result}");
            assert_eq!(result["subtests_passed"], 2, "{engine}, GC={gc}: {result}");
            assert_eq!(result["subtests_total"], 2, "{engine}, GC={gc}: {result}");
        }
    }
}
