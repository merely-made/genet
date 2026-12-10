// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Census over the Khronos WebGL conformance suite: run every listed page
//! through the harness with the wgpu-backed context and write one JSON line
//! per page. A driver outside the process owns the list, resumes after a
//! crash or hang by reading the `start` markers, and does the arithmetic.
//!
//! Inputs, all environment variables:
//! - `GENET_WEBGL_CENSUS_LIST`: file of paths relative to `tests/wpt/webgl/tests`.
//! - `GENET_WEBGL_CENSUS_OUT`: JSON-lines file, appended.
//! - `GENET_WEBGL_CENSUS_ENGINE`: `boa` (default) or `nova`.
//! - `GENET_WEBGL_CENSUS_DEADLINE`: per-page drive deadline in seconds (default 10).

use std::fs;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use serde_json::json;

use crate::harness::{
    DiskLoader, Engine, HarnessOutcome, run_test_with_webgl, set_drive_deadline_secs,
};
use crate::webgl_conformance::webgl_factory;

/// Failing subtests kept per page; the count is always exact.
const FAILURE_SAMPLE: usize = 8;
const MESSAGE_CHARS: usize = 300;

fn clip(s: &str) -> String {
    s.chars().take(MESSAGE_CHARS).collect()
}

fn record(rel: &str, outcome: HarnessOutcome) -> serde_json::Value {
    let (kind, reason, message, results) = match outcome {
        HarnessOutcome::Ran(results) => ("ran", None, None, results),
        HarnessOutcome::Stopped {
            results,
            reason,
            message,
        } => ("stopped", Some(reason.to_string()), message, results),
        HarnessOutcome::Threw(message) => ("threw", None, Some(message), Vec::new()),
    };
    let pass = results.iter().filter(|r| r.passed()).count();
    let failures: Vec<_> = results
        .iter()
        .filter(|r| !r.passed())
        .take(FAILURE_SAMPLE)
        .map(|r| {
            json!({
                "name": clip(&r.name),
                "status": r.status,
                "message": r.message.as_deref().map(clip),
            })
        })
        .collect();
    json!({
        "test": rel,
        "outcome": kind,
        "reason": reason,
        "message": message.as_deref().map(clip),
        "pass": pass,
        "fail": results.len() - pass,
        "failures": failures,
    })
}

#[test]
#[ignore = "census: driven by an external list, see the module comment"]
fn webgl_conformance_census() {
    let list = std::env::var("GENET_WEBGL_CENSUS_LIST").expect("GENET_WEBGL_CENSUS_LIST");
    let out = std::env::var("GENET_WEBGL_CENSUS_OUT").expect("GENET_WEBGL_CENSUS_OUT");
    let engine = match std::env::var("GENET_WEBGL_CENSUS_ENGINE").as_deref() {
        Ok("nova") => Engine::Nova,
        _ => Engine::Boa,
    };
    let deadline = std::env::var("GENET_WEBGL_CENSUS_DEADLINE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    set_drive_deadline_secs(deadline);

    let wpt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
    let tests_root = wpt.join("webgl/tests");
    let testharness_js =
        fs::read_to_string(wpt.join("tests/resources/testharness.js")).expect("testharness.js");
    let mut sink = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&out)
        .expect("open census output");
    let mut emit = |value: serde_json::Value| {
        writeln!(sink, "{value}").expect("write census line");
        sink.flush().expect("flush census line");
    };

    for rel in fs::read_to_string(&list).expect("read census list").lines() {
        let rel = rel.trim();
        if rel.is_empty() {
            continue;
        }
        emit(json!({ "start": rel }));
        let test_path = tests_root.join(rel);
        let Ok(html) = fs::read_to_string(&test_path) else {
            emit(json!({ "test": rel, "outcome": "missing", "pass": 0, "fail": 0 }));
            continue;
        };
        let base_dir = test_path.parent().expect("test directory").to_path_buf();
        let ran = catch_unwind(AssertUnwindSafe(|| {
            let loader = DiskLoader::new(base_dir.as_path(), tests_root.as_path());
            run_test_with_webgl(
                &testharness_js,
                &html,
                &loader,
                None,
                None,
                None,
                Some(webgl_factory()),
                engine,
            )
        }));
        emit(match ran {
            Ok(outcome) => record(rel, outcome),
            Err(panic) => {
                let message = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("panic");
                json!({
                    "test": rel, "outcome": "panic", "message": clip(message),
                    "pass": 0, "fail": 0,
                })
            },
        });
    }
}
