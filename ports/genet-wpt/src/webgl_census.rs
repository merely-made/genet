// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Run the Khronos import through the production GPU host and the WPT harness.
//! The driver in upstream/webgl_census.py supplies the versioned page list,
//! owns the watchdog, and resumes from the per-page journal.

use std::fs;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, mpsc};

use genet_render_host::{RenderCore, webgl::WebGlHost};
use netrender::NetrenderOptions;
use script_runtime_api::WebGlFactory;
use serde_json::{Value, json};

use crate::harness::{
    DiskLoader, Engine, HarnessOutcome, StyleRoute, run_test_with_encoding_and_style,
    run_test_with_webgl, set_drive_deadline_secs,
};
use crate::net::{self, ServerCtx};

const FAILURE_SAMPLE: usize = 8;
const MESSAGE_CHARS: usize = 300;
const GL_CLEAR: &str = "conformance/rendering/gl-clear.html";

fn wpt_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt")
}

fn harness_source() -> String {
    fs::read_to_string(wpt_root().join("tests/resources/testharness.js")).expect("testharness.js")
}

fn webgl_factory() -> WebGlFactory {
    static HOST: OnceLock<WebGlHost> = OnceLock::new();
    let host = HOST.get_or_init(|| {
        // Match Ortet's boot policy, independent of any surface or window.
        let core = RenderCore::boot(NetrenderOptions {
            tile_cache_size: Some(64),
            enable_vello: true,
            ..NetrenderOptions::for_untrusted_content()
        })
        .expect("boot Ortet's render core for the census");
        let adapter = core.renderer().wgpu_device.core.adapter.get_info();
        eprintln!("WebGL production host: {adapter:?}");
        WebGlHost::new(core.device().clone(), core.queue().clone())
    });
    Box::new(move |width, height| host.create_handler(width, height))
}

fn connect_server(origin: String) -> ServerCtx {
    static TRUST: OnceLock<()> = OnceLock::new();
    TRUST.get_or_init(|| {
        let ca_path = wpt_root().join("tests/tools/certs/cacert.pem");
        net::trust_wpt_ca(&ca_path).expect("trust WPT server CA");
    });
    ServerCtx::connect(origin).expect("connect to wpt serve")
}

fn webgl_url(rel: &str, profile: &str) -> String {
    let separator = if rel.contains('?') { '&' } else { '?' };
    format!("webgl/{rel}{separator}webglVersion={profile}&quiet=1")
}

fn run_served(
    testharness: &str,
    page: net::LoadedHtmlDocument,
    server: &ServerCtx,
    engine: Engine,
) -> HarnessOutcome {
    let loader = server.loader(&page.final_url, page.headers);
    let (event_tx, event_rx) = mpsc::channel::<net::FetchEvent>();
    let fetch = net::NetFetchHandler::new(event_tx.clone());
    let sockets = net::NetWebSocketHandler::new(event_tx);
    let completion = net::ChannelCompletion::new(event_rx);

    run_test_with_encoding_and_style(
        testharness,
        &page.document.source,
        &loader,
        Some(&page.final_url),
        Some(Box::new(fetch)),
        Some(Box::new(sockets)),
        Some(&completion),
        Some(webgl_factory()),
        engine,
        StyleRoute::Livery,
        page.document.encoding,
    )
}

fn served_page(server: &ServerCtx, rel: &str, profile: &str) -> Option<net::LoadedHtmlDocument> {
    let location = webgl_url(rel, profile);
    net::set_page_origin(server.origin_for(&location));
    net::http_get_document(&server.doc_url(&location), Default::default())
}

fn run_disk(testharness: &str, rel: &str, profile: &str, engine: Engine) -> Option<HarnessOutcome> {
    let root = wpt_root().join("webgl/tests");
    let test_path = root.join(rel);
    let base_dir = test_path.parent().expect("test directory");
    let html = fs::read_to_string(&test_path).ok()?;
    let mut url = url::Url::from_file_path(&test_path).expect("absolute test path");
    url.query_pairs_mut()
        .append_pair("webglVersion", profile)
        .append_pair("quiet", "1");
    let loader = DiskLoader::new(base_dir, &root);
    Some(run_test_with_webgl(
        testharness,
        &html,
        &loader,
        Some(url.as_str()),
        None,
        None,
        Some(webgl_factory()),
        engine,
    ))
}

fn clip(s: &str) -> String {
    s.chars().take(MESSAGE_CHARS).collect()
}

fn subtest(result: &script_runtime_api::TestResult) -> Value {
    json!({
        "name": clip(&result.name),
        "status": result.status,
        "message": result.message.as_deref().map(clip),
    })
}

fn record(rel: &str, profile: &str, outcome: HarnessOutcome) -> Value {
    let (kind, reason, message, results) = match outcome {
        HarnessOutcome::Ran(results) => ("ran", None, None, results),
        HarnessOutcome::Stopped {
            results,
            reason,
            message,
        } => ("stopped", Some(reason), message, results),
        HarnessOutcome::Threw(message) => ("threw", None, Some(message), Vec::new()),
    };
    let pass = results.iter().filter(|r| r.passed()).count();
    let failures: Vec<_> = results
        .iter()
        .filter(|r| !r.passed())
        .take(FAILURE_SAMPLE)
        .map(subtest)
        .collect();
    // This Khronos wrapper test runs at completion, but represents no GL call.
    let last_subtest = results
        .iter()
        .rfind(|r| r.name != "Overall test")
        .or_else(|| results.last())
        .map(subtest);
    json!({
        "test": rel,
        "profile": profile,
        "outcome": kind,
        "reason": reason,
        "message": message.as_deref().map(clip),
        "pass": pass,
        "fail": results.len() - pass,
        "last_subtest": last_subtest,
        "failures": failures,
    })
}

#[test]
#[ignore = "census: use upstream/webgl_census.py"]
fn webgl_conformance_census() {
    let list = std::env::var_os("GENET_WEBGL_CENSUS_LIST").expect("GENET_WEBGL_CENSUS_LIST");
    let out = std::env::var_os("GENET_WEBGL_CENSUS_OUT").expect("GENET_WEBGL_CENSUS_OUT");
    let engine = match std::env::var("GENET_WEBGL_CENSUS_ENGINE").as_deref() {
        Ok("bole" | "boa") => Engine::Boa,
        Ok("vano" | "nova") => Engine::Nova,
        _ => panic!("GENET_WEBGL_CENSUS_ENGINE must select bole or vano"),
    };
    let deadline = std::env::var("GENET_WEBGL_CENSUS_DEADLINE")
        .map(|value| value.parse().expect("numeric per-page deadline in seconds"))
        .unwrap_or(10);
    set_drive_deadline_secs(deadline);
    crate::worker_helper::announce_if_missing();
    let server = std::env::var("GENET_WEBGL_CENSUS_SERVER_BASE")
        .ok()
        .map(connect_server);
    let testharness = harness_source();
    // Fail before the first page start if the production host cannot boot.
    drop(webgl_factory());
    let mut sink = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
        .expect("open census output");
    let mut emit = |value: Value| {
        writeln!(sink, "{value}").expect("write census line");
        sink.flush().expect("flush census line");
    };

    for line in fs::read_to_string(list).expect("read census list").lines() {
        let (profile, rel) = line.split_once('\t').expect("profile and relative path");
        assert!(matches!(profile, "1" | "2"));
        emit(json!({ "start": rel, "profile": profile }));
        let ran = catch_unwind(AssertUnwindSafe(|| match &server {
            Some(server) => served_page(server, rel, profile)
                .map(|page| run_served(&testharness, page, server, engine)),
            None => run_disk(&testharness, rel, profile, engine),
        }));
        emit(match ran {
            Ok(Some(outcome)) => record(rel, profile, outcome),
            Ok(None) => json!({
                "test": rel, "profile": profile, "outcome": "load-failed",
                "pass": 0, "fail": 0,
            }),
            Err(panic) => {
                let message = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("panic");
                json!({
                    "test": rel, "profile": profile, "outcome": "panic", "message": clip(message),
                    "pass": 0, "fail": 0,
                })
            },
        });
    }
}

fn assert_pass(test: &str, outcome: HarnessOutcome, engine: Engine) -> u64 {
    let verdict = record(test, "1", outcome);
    assert_eq!(verdict["outcome"], "ran", "{engine:?}: {verdict:#}");
    let passed = verdict["pass"].as_u64().unwrap_or(0);
    assert!(passed > 0, "{engine:?}: {verdict:#}");
    assert_eq!(verdict["fail"], 0, "{engine:?}: {verdict:#}");
    passed
}

#[test]
fn gl_clear_conformance_uses_the_production_host() {
    let harness = harness_source();
    for engine in [Engine::Boa, Engine::Nova] {
        let outcome = run_disk(&harness, GL_CLEAR, "1", engine).expect("imported gl-clear page");
        assert_pass(GL_CLEAR, outcome, engine);
    }
}

#[test]
#[ignore = "requires wpt serve with the WebGL import mounted"]
fn gl_clear_and_resource_controls_over_wpt_serve() {
    let origin = std::env::var("GENET_WEBGL_CENSUS_SERVER_BASE").expect("WPT server base");
    let server = connect_server(origin);
    let harness = harness_source();
    for engine in [Engine::Boa, Engine::Nova] {
        let mut page = served_page(&server, GL_CLEAR, "1").expect("served gl-clear page");
        assert_pass(
            GL_CLEAR,
            run_served(&harness, page.clone(), &server, engine),
            engine,
        );

        // Give fetch and XHR the served page's URL and headers. The asset is
        // unchanged Khronos input; the missing path must return a real 404.
        page.document.source = r#"<!doctype html>
<script>
const shaderUrl = '../ogles/GL2FixedTests/default_shaders/default.frag';

promise_test(async () => {
    const shader = await fetch(shaderUrl);
    assert_equals(shader.status, 200);
    assert_true((await shader.text()).includes('gl_FragColor'));
    const missingShader = await fetch(shaderUrl + '.missing');
    assert_equals(missingShader.status, 404);
}, 'fetch loads a relative shader and reports a missing shader');

function fetchShaderByXhr(url) {
    return new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        xhr.open('GET', url);
        xhr.onload = () => resolve(xhr);
        xhr.onerror = () => reject(new Error('XHR network error for ' + url));
        xhr.send();
    });
}

promise_test(async () => {
    const shader = await fetchShaderByXhr(shaderUrl);
    assert_equals(shader.status, 200);
    assert_true(shader.responseText.includes('gl_FragColor'));
    const missingShader = await fetchShaderByXhr(shaderUrl + '.missing');
    assert_equals(missingShader.status, 404);
}, 'XHR loads a relative shader and reports a missing shader');
</script>"#
            .to_owned();
        let controls = assert_pass(
            "served-shader-resource-controls",
            run_served(&harness, page, &server, engine),
            engine,
        );
        assert_eq!(
            controls, 2,
            "{engine:?}: both resource controls must report"
        );
    }
}
