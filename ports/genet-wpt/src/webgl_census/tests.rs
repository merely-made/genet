// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) fn control(engine: Engine, body: &str, install_reporter: bool) -> Value {
    let html = format!(
        r#"<!doctype html>
<meta name="timeout" content="long">
<script src="../../js/js-test-pre.js"></script>
<script>{body}</script>"#
    );
    control_page(engine, &html, install_reporter)
}

fn control_page(engine: Engine, html: &str, install_reporter: bool) -> Value {
    let suite = wpt_root().join("webgl/tests");
    let directory = suite.join("conformance/rendering");
    let loader = DiskLoader::new(&directory, &suite);
    let url = url::Url::from_file_path(directory.join("reporter-control.html")).unwrap();
    let mut capture = KhronosCapture::default();
    let outcome = run_test_with_capture(
        &harness_source(),
        html,
        &loader,
        Some(url.as_str()),
        None,
        None,
        None,
        None,
        engine,
        StyleRoute::Livery,
        Default::default(),
        install_reporter.then_some(&mut capture),
    );
    record(
        "reporter-control.html",
        "1",
        CaseReports::from_capture(outcome, capture, html),
    )
}

#[test]
#[ignore = "million-callback reporter-only control; run in release"]
fn millions_of_callbacks_do_not_create_wpt_results() {
    for engine in [Engine::Boa, Engine::Nova] {
        let result = control(
            engine,
            r#"
for (let i = 1; i < 4000000; ++i) {
    window.reportTestResultsToHarness(true, 'bulk result');
}
window.reportTestResultsToHarness(true, 'last of four million');
test(() => {}, 'ordinary WPT result');
window.notifyFinishedToHarness();
"#,
            true,
        );
        assert_eq!(result["outcome"], "ran", "{engine:?}: {result:#}");
        assert_eq!(
            result["khronos"]["pass"], 4_000_000,
            "{engine:?}: {result:#}"
        );
        assert_eq!(
            result["khronos"]["finish_calls"], 1,
            "{engine:?}: {result:#}"
        );
        assert_eq!(result["wpt"]["mode"], "ordinary", "{engine:?}: {result:#}");
        assert_eq!(result["wpt"]["subtests"], 2, "{engine:?}: {result:#}");
        assert_eq!(result["pass"], 4_000_001, "{engine:?}: {result:#}");
        assert_eq!(result["fail"], 0, "{engine:?}: {result:#}");
        assert_eq!(
            result["last_subtest"]["name"], "last of four million",
            "{engine:?}: {result:#}"
        );
        assert_eq!(result["failures"].as_array().unwrap().len(), 0);
    }
}

#[test]
fn late_failures_survive_successful_wpt_completion() {
    for engine in [Engine::Boa, Engine::Nova] {
        let result = control(
            engine,
            r#"
window.reportTestResultsToHarness(true, 'first pass');
for (let i = 1; i <= 12; ++i) {
    window.reportTestResultsToHarness(false, 'failed case ' + i);
}
window.notifyFinishedToHarness();
"#,
            true,
        );
        assert_eq!(result["wpt"]["outcome"], "ran", "{engine:?}: {result:#}");
        assert_eq!(result["pass"], 1, "{engine:?}: {result:#}");
        assert_eq!(result["fail"], 12, "{engine:?}: {result:#}");
        assert_eq!(result["last_subtest"]["name"], "failed case 12");
        assert_eq!(result["failures"].as_array().unwrap().len(), 8);
    }
}

#[test]
fn successful_callbacks_cannot_hide_wpt_errors_or_timeouts() {
    for engine in [Engine::Boa, Engine::Nova] {
        let thrown = control(
            engine,
            r#"
window.reportTestResultsToHarness(true, 'before throw');
throw new Error('reporter tail throw');
"#,
            true,
        );
        assert_ne!(thrown["outcome"], "ran", "{engine:?}: {thrown:#}");
        assert_eq!(thrown["khronos"]["pass"], 1, "{engine:?}: {thrown:#}");
        assert!(
            thrown["message"]
                .as_str()
                .unwrap_or("")
                .contains("reporter tail throw"),
            "{engine:?}: {thrown:#}",
        );

        let timed_out = control(
            engine,
            r#"
window.reportTestResultsToHarness(true, 'before timeout');
async_test('deliberately pending ordinary test');
window.notifyFinishedToHarness();
setTimeout(timeout, 1);
"#,
            true,
        );
        assert_eq!(timed_out["outcome"], "stopped", "{engine:?}: {timed_out:#}");
        assert_eq!(
            timed_out["reason"], "harness-timeout",
            "{engine:?}: {timed_out:#}"
        );
        assert_eq!(timed_out["khronos"]["pass"], 1, "{engine:?}: {timed_out:#}");
        assert_eq!(
            timed_out["khronos"]["finish_calls"], 1,
            "{engine:?}: {timed_out:#}"
        );
    }
}

#[test]
fn skip_or_missing_instrumentation_cannot_manufacture_a_pass() {
    for engine in [Engine::Boa, Engine::Nova] {
        let skipped = control(
            engine,
            r#"
reportSkippedTestResultsToHarness(true, 'intentionally skipped');
window.notifyFinishedToHarness();
"#,
            true,
        );
        assert_eq!(skipped["outcome"], "ran", "{engine:?}: {skipped:#}");
        assert_eq!(
            skipped["wpt"]["mode"], "khronos-wrapper",
            "{engine:?}: {skipped:#}"
        );
        assert_eq!(skipped["skip"], 1, "{engine:?}: {skipped:#}");
        assert_eq!(skipped["pass"], 0, "{engine:?}: {skipped:#}");

        let missing = control(
            engine,
            r#"
test(() => {}, 'ordinary test');
window.notifyFinishedToHarness();
"#,
            false,
        );
        assert_eq!(missing["wpt"]["outcome"], "ran", "{engine:?}: {missing:#}");
        assert_eq!(missing["outcome"], "stopped", "{engine:?}: {missing:#}");
        assert_eq!(
            missing["reason"], "khronos-capture-failed",
            "{engine:?}: {missing:#}"
        );
    }
}

#[test]
fn standalone_khronos_finish_is_separate_from_an_authored_wpt_timeout() {
    const BODY: &str = r#"<script>
const callback = window.parent.webglTestHarness;
callback.reportResults(location.pathname, true, "standalone rendered assertion");
callback.notifyFinished(location.pathname);
</script>"#;
    for engine in [Engine::Boa, Engine::Nova] {
        let standalone = control_page(engine, &format!("<!doctype html>{BODY}"), true);
        assert_eq!(standalone["pass"], 1, "{engine:?}: {standalone:#}");
        assert_eq!(standalone["outcome"], "ran", "{engine:?}: {standalone:#}");
        assert_eq!(
            standalone["wpt"]["mode"], "none",
            "{engine:?}: {standalone:#}"
        );
        assert_eq!(
            standalone["wpt"]["reason"], "harness-timeout",
            "{engine:?}: {standalone:#}"
        );

        let authored_wpt = control_page(
            engine,
            &format!(r#"<!doctype html><script src=/resources/testharness.js></script>{BODY}"#),
            true,
        );
        assert_eq!(authored_wpt["pass"], 1, "{engine:?}: {authored_wpt:#}");
        assert_eq!(
            authored_wpt["outcome"], "stopped",
            "{engine:?}: {authored_wpt:#}"
        );
        assert_eq!(
            authored_wpt["reason"], "harness-timeout",
            "{engine:?}: {authored_wpt:#}"
        );
    }
}

#[test]
#[ignore = "requires wpt serve with the WebGL import mounted"]
fn served_classics_use_http_without_claiming_worker_or_document_requests() {
    use crate::harness::ScriptSrcLoader as _;

    let origin = std::env::var("GENET_WEBGL_CENSUS_SERVER_BASE").expect("WPT server base");
    let server = connect_server(origin);
    let loader = server.loader(
        &server.doc_url("webgl/conformance2/sync/sync-webgl-specific.html"),
        vec![],
    );
    let route = loader
        .resource_route()
        .expect("served document classic route");
    let epilogue = server.doc_url("webgl/js/js-test-post.js");
    let source = route
        .load_classic_script(&epilogue, None, None)
        .expect("existing original Khronos epilogue");
    assert!(source.contains("notifyFinishedToHarness()"));
    let mut subdomain = url::Url::parse(&epilogue).unwrap();
    subdomain.set_host(Some("www.web-platform.test")).unwrap();
    assert_eq!(
        net::http_get(subdomain.as_str()).as_deref(),
        Some(source.as_str())
    );
    assert!(net::http_get("https://get.webgl.org/conformance-resources/opengl_logo.jpg").is_none());
    assert_eq!(
        loader.load_script("../../js/js-test-post.js").as_deref(),
        Some(source.as_str())
    );
    assert!(
        route
            .load_classic_script(&format!("{epilogue}.missing"), None, None)
            .is_none()
    );
    assert!(
        route
            .load_classic_script(&epilogue, None, Some("sha256-wrong"))
            .is_none()
    );

    // A worker fetch needs the actual response metadata, not synthetic script
    // text. The standalone resource route must not claim it or a navigation.
    assert!(route.load(&epilogue).is_none());
    assert!(route.load_document(&epilogue).is_none());
}
