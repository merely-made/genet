// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use script_runtime_api::TestResult;
use serde::{Deserialize, Serialize};

use crate::harness::{HarnessOutcome, KhronosCapture, declares_wpt_harness};

#[derive(Debug, Deserialize, Serialize)]
struct Sample {
    name: String,
    status: i64,
    message: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct KhronosReport {
    pass: u64,
    fail: u64,
    skip: u64,
    finish_calls: u64,
    wrong_path_calls: u64,
    wpt_started: bool,
    last_subtest: Option<Sample>,
    failures: Vec<Sample>,
    #[serde(default)]
    absent_extensions: Vec<String>,
}

pub(super) struct CaseReports {
    wpt: HarnessOutcome,
    khronos: Result<Option<KhronosReport>, String>,
    idle_wpt_timeout: bool,
}

impl CaseReports {
    pub(super) fn from_capture(wpt: HarnessOutcome, capture: KhronosCapture, html: &str) -> Self {
        let khronos = capture
            .result
            .map(|result| {
                serde_json::from_str::<KhronosReport>(&result?)
                    .map_err(|error| format!("decode the Khronos reporter: {error}"))
            })
            .transpose();
        // The old prelude is always present, even for a standalone Khronos
        // page. WPT times out an empty test list. Never waive a timeout from
        // an authored WPT harness or from one that registered real work.
        let idle_wpt_timeout = match (&wpt, &khronos) {
            (
                HarnessOutcome::Stopped {
                    results,
                    reason: "harness-timeout",
                    message: None,
                },
                Ok(Some(report)),
            ) if results.is_empty() && report.finished_without_wpt() => !declares_wpt_harness(html),
            _ => false,
        };
        Self {
            wpt,
            khronos,
            idle_wpt_timeout,
        }
    }
}

impl KhronosReport {
    fn has_reports(&self) -> bool {
        self.pass != 0 || self.fail != 0 || self.skip != 0
    }

    fn has_activity(&self) -> bool {
        self.has_reports() || self.finish_calls != 0
    }

    fn finished_without_wpt(&self) -> bool {
        self.has_reports()
            && self.finish_calls == 1
            && self.wrong_path_calls == 0
            && !self.wpt_started
    }
}

pub(super) fn record(rel: &str, profile: &str, reports: CaseReports) -> serde_json::Value {
    use serde_json::json;

    let (wpt_outcome, wpt_reason, message, mut ordinary) = match reports.wpt {
        HarnessOutcome::Ran(results) => ("ran", None, None, results),
        HarnessOutcome::Stopped {
            results,
            reason,
            message,
        } => ("stopped", Some(reason), message, results),
        HarnessOutcome::Threw(message) => ("threw", None, Some(message), Vec::new()),
    };
    let (khronos, capture_error) = match reports.khronos {
        Ok(None) if wpt_outcome == "ran" => (None, Some("no Khronos snapshot".to_owned())),
        Ok(report) => (report, None),
        Err(error) => (None, Some(error)),
    };
    let (mut outcome, mut reason) = if reports.idle_wpt_timeout {
        ("ran", None)
    } else {
        (wpt_outcome, wpt_reason)
    };
    if wpt_outcome == "ran" {
        let capture_failure = if capture_error.is_some() {
            Some("khronos-capture-failed")
        } else {
            khronos.as_ref().and_then(|report| {
                if report.wrong_path_calls != 0 {
                    Some("khronos-unexpected-page")
                } else if report.has_activity() && report.finish_calls != 1 {
                    Some("khronos-incomplete")
                } else {
                    None
                }
            })
        };
        if let Some(failure) = capture_failure {
            outcome = "stopped";
            reason = Some(failure);
        }
    }

    let wpt_subtests = ordinary.len();
    let wpt_mode = if ordinary.iter().any(|test| test.name != "Overall test") {
        "ordinary"
    } else if wpt_subtests > 0 {
        "khronos-wrapper"
    } else if khronos.as_ref().is_some_and(|report| report.wpt_started) {
        "unreported"
    } else {
        "none"
    };
    // js-test-pre's successful completion wrapper is not a GL assertion.
    ordinary.retain(|result| result.name != "Overall test" || !result.passed());
    let wpt_pass = ordinary.iter().filter(|result| result.passed()).count() as u64;
    let wpt_fail = ordinary.len() as u64 - wpt_pass;
    let khr_pass = khronos.as_ref().map_or(0, |report| report.pass);
    let khr_fail = khronos.as_ref().map_or(0, |report| report.fail);
    let skip = khronos.as_ref().map_or(0, |report| report.skip);
    let last_khronos_subtest = khronos
        .as_ref()
        .and_then(|report| report.last_subtest.as_ref());
    let last_wpt_subtest = ordinary.last().map(subtest);
    let last_subtest =
        last_khronos_subtest.map_or_else(|| json!(last_wpt_subtest), |sample| json!(sample));
    let failures = khronos
        .iter()
        .flat_map(|report| report.failures.iter().map(|sample| json!(sample)))
        .chain(
            ordinary
                .iter()
                .filter(|result| !result.passed())
                .map(|r| json!(subtest(r))),
        )
        .take(8)
        .collect::<Vec<_>>();
    json!({
        "test": rel,
        "profile": profile,
        "outcome": outcome,
        "reason": reason,
        "message": message.as_deref().map(clip),
        "pass": wpt_pass + khr_pass,
        "fail": wpt_fail + khr_fail,
        "skip": skip,
        "last_subtest": last_subtest,
        "failures": failures,
        "wpt": {
            "mode": wpt_mode, "outcome": wpt_outcome, "reason": wpt_reason,
            "subtests": wpt_subtests,
            "pass": wpt_pass, "fail": wpt_fail, "last_subtest": last_wpt_subtest,
        },
        "khronos": khronos.as_ref().map(|report| json!({
            "pass": report.pass, "fail": report.fail, "skip": report.skip,
            "finish_calls": report.finish_calls, "wrong_path_calls": report.wrong_path_calls,
            "absent_extensions": report.absent_extensions,
        })),
        "capture_error": capture_error.as_deref().map(clip),
    })
}

fn clip(s: &str) -> String {
    s.chars().take(300).collect()
}

fn subtest(result: &TestResult) -> Sample {
    Sample {
        name: clip(&result.name),
        status: result.status,
        message: result.message.as_deref().map(clip),
    }
}
