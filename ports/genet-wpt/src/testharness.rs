use super::*;

pub(crate) struct OneOutcome {
    pub(crate) record: ActualRecord,
    pub(crate) detail: Option<String>,
    pub(crate) failures: Vec<String>,
}

struct RunCtx<'a> {
    testharness_js: &'a str,
    #[cfg(feature = "netfetch")]
    server: &'a Option<net::ServerCtx>,
    nova_template: Option<&'a mut harness::NovaHarnessTemplate>,
}

pub(crate) fn testharness(tests: &[TestCase], args: &Args) {
    crate::worker_helper::announce_if_missing();
    let tests_root = Path::new(&args.tests_root);
    let th_path = tests_root.join("resources/testharness.js");
    let testharness_js = match fs::read_to_string(&th_path) {
        Ok(s) => s,
        Err(_) => {
            eprintln!("testharness.js not found at {}", th_path.display());
            std::process::exit(2);
        },
    };

    #[cfg(feature = "netfetch")]
    let server = setup_server(args);
    #[cfg(not(feature = "netfetch"))]
    if args.spawn_server || args.server_base.is_some() {
        eprintln!("server mode (--server-base / --spawn-server) needs `--features netfetch`");
        std::process::exit(2);
    }

    let prev = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));

    let actuals = if args.in_process {
        let mut nova_template = nova_template(args, &testharness_js);
        let mut ctx = RunCtx {
            testharness_js: &testharness_js,
            #[cfg(feature = "netfetch")]
            server: &server,
            nova_template: nova_template.as_mut(),
        };
        let mut run = |tests: &[TestCase]| -> Vec<ActualRecord> {
            let run_and_print = |test| {
                let outcome = run_one(test, args, &mut ctx);
                print_outcome(&outcome, args.verbose);
                outcome.record
            };
            tests.iter().map(run_and_print).collect()
        };
        let mut actuals = run(tests);
        varies::settle(args, tests, &mut actuals, run);
        actuals
    } else {
        #[cfg(feature = "netfetch")]
        let base = server.as_ref().map(|s| s.origin.clone());
        #[cfg(not(feature = "netfetch"))]
        let base: Option<String> = None;
        let run = |tests: &[TestCase]| run_isolated(tests, args, base.as_deref());
        let mut actuals = run(tests);
        varies::settle(args, tests, &mut actuals, run);
        actuals
    };

    panic::set_hook(prev);

    let mut counts = [0usize; 5];
    let (mut sub_passed, mut sub_varying, mut sub_total) = (0usize, 0usize, 0usize);
    let mut varying = 0;
    for record in &actuals {
        if record.varies() {
            varying += 1;
        } else {
            counts[status_index(record.status)] += 1;
        }
        if let Some((passed, differing, total)) = varies::counted(record) {
            sub_passed += passed;
            sub_varying += differing;
            sub_total += total;
        }
    }
    println!(
        "\ntestharness [{}]: {} all-pass, {} with-failures, {} errored, \
         {} no-results, {} skipped, {varying} varying (of {} files); \
         subtests {sub_passed}/{sub_total} passed, {sub_varying} varying",
        args.engine.label(),
        counts[0],
        counts[1],
        counts[2],
        counts[3],
        counts[4],
        tests.len(),
    );
    #[cfg(feature = "netfetch")]
    drop(server);
    // Element canvases are the only thing that this lane draws with a GPU.
    let graphics = args.canvas_gpu.then(render::Renderer::boot);
    let graphics = graphics
        .and_then(Result::ok)
        .map(|renderer| renderer.graphics());
    finish_expectations(args, "testharness", graphics.as_deref(), &actuals);
}

fn status_index(status: &str) -> usize {
    match status {
        "pass" => 0,
        "fail" => 1,
        "error" => 2,
        "no-results" => 3,
        _ => 4,
    }
}

fn nova_template(args: &Args, testharness_js: &str) -> Option<harness::NovaHarnessTemplate> {
    if args.engine != harness::Engine::Nova {
        return None;
    }
    match harness::NovaHarnessTemplate::new(testharness_js) {
        Ok(template) => Some(template),
        Err(e) => {
            eprintln!("Nova harness template init failed: {e}");
            std::process::exit(2);
        },
    }
}

fn static_status(status: &str) -> &'static str {
    match status {
        "pass" => "pass",
        "fail" => "fail",
        "no-results" => "no-results",
        "skip" => "skip",
        _ => "error",
    }
}

fn run_one(test: &TestCase, args: &Args, ctx: &mut RunCtx<'_>) -> OneOutcome {
    let tests_root = Path::new(&args.tests_root);
    let plain = |record: ActualRecord| OneOutcome {
        record,
        detail: None,
        failures: Vec::new(),
    };

    if test.kind != Kind::Testharness {
        return plain(ActualRecord::with_reason(test, "skip", "non-testharness"));
    }

    #[cfg(feature = "netfetch")]
    let (html, final_url) = if let Some(s) = ctx.server {
        net::set_page_origin(s.origin_for(test.name()));
        match net::http_get_document(&s.doc_url(test.name()), Default::default()) {
            Some(t) => (t.document, Some((t.final_url, t.headers))),
            None => {
                return OneOutcome {
                    record: ActualRecord::with_reason(test, "error", "fetch-load-failed"),
                    detail: Some("fetch".to_string()),
                    failures: Vec::new(),
                };
            },
        }
    } else {
        match build_test_html_disk(test) {
            TestHtml::Html(h) => (h, None),
            TestHtml::Skip(reason) => {
                return plain(ActualRecord::with_reason(test, "skip", reason));
            },
            TestHtml::ReadError => {
                return OneOutcome {
                    record: ActualRecord::with_reason(test, "error", "read-failed"),
                    detail: Some("read".to_string()),
                    failures: Vec::new(),
                };
            },
        }
    };
    #[cfg(not(feature = "netfetch"))]
    let html = match build_test_html_disk(test) {
        TestHtml::Html(h) => h,
        TestHtml::Skip(reason) => {
            return plain(ActualRecord::with_reason(test, "skip", reason));
        },
        TestHtml::ReadError => {
            return OneOutcome {
                record: ActualRecord::with_reason(test, "error", "read-failed"),
                detail: Some("read".to_string()),
                failures: Vec::new(),
            };
        },
    };

    let base_dir = test.path.parent().unwrap_or(tests_root);
    let disk = harness::DiskLoader::new(base_dir, tests_root);
    let testharness_js = ctx.testharness_js;
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        #[cfg(feature = "netfetch")]
        if let Some(s) = ctx.server {
            let (ev_tx, ev_rx) = std::sync::mpsc::channel::<net::FetchEvent>();
            let (doc_url, doc_headers) = final_url
                .clone()
                .unwrap_or_else(|| (s.doc_url(test.name()), Vec::new()));
            let loader = s.loader(&doc_url, doc_headers);
            let handler = net::NetFetchHandler::new(ev_tx.clone());
            let sockets = net::NetWebSocketHandler::new(ev_tx);
            let completion = net::ChannelCompletion::new(ev_rx);
            if let Some(template) = ctx.nova_template.as_mut() {
                return template.run_document(
                    &html,
                    &loader,
                    Some(&doc_url),
                    Some(Box::new(handler)),
                    Some(Box::new(sockets)),
                    Some(&completion),
                    None,
                    args.renderer.harness_style(),
                );
            }
            return harness::run_document(
                testharness_js,
                &html,
                &loader,
                Some(&doc_url),
                Some(Box::new(handler)),
                Some(Box::new(sockets)),
                Some(&completion),
                None,
                args.engine,
                args.renderer.harness_style(),
            );
        }
        let doc_url = test.disk_doc_url();
        let files = || -> Option<Box<dyn script_runtime_api::FetchHandler>> {
            Some(Box::new(crate::disk_fetch::DiskFetch {
                tests_root: tests_root.into(),
            }))
        };
        if let Some(template) = ctx.nova_template.as_mut() {
            return template.run_document(
                &html,
                &disk,
                Some(&doc_url),
                files(),
                None,
                None,
                None,
                args.renderer.harness_style(),
            );
        }
        harness::run_document(
            testharness_js,
            &html,
            &disk,
            Some(&doc_url),
            files(),
            None,
            None,
            None,
            args.engine,
            args.renderer.harness_style(),
        )
    }));

    let handler_skipped = disk.saw_server_handler();
    let reason = |fallback: &'static str| -> &'static str {
        if handler_skipped {
            "server-side-handler"
        } else {
            fallback
        }
    };

    match result {
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("non-string panic")
                .to_string();
            OneOutcome {
                record: ActualRecord::with_reason(test, "error", "panic"),
                detail: Some(format!("({message})")),
                failures: Vec::new(),
            }
        },
        Ok(harness::HarnessOutcome::Threw(msg)) => OneOutcome {
            record: ActualRecord::with_reason(test, "error", reason("evaluation-threw")),
            detail: Some(format!("({msg})")),
            failures: Vec::new(),
        },
        Ok(harness::HarnessOutcome::Ran(results)) => {
            classify_results(test, results, None, reason("no-subtests"))
        },
        Ok(harness::HarnessOutcome::Stopped {
            results,
            reason: stopped_reason,
            message,
        }) => classify_results(
            test,
            results,
            Some((stopped_reason, message)),
            stopped_reason,
        ),
    }
}

fn classify_results(
    test: &TestCase,
    results: Vec<script_runtime_api::TestResult>,
    stopped: Option<(&'static str, Option<String>)>,
    empty_reason: &'static str,
) -> OneOutcome {
    let total = results.len();
    if let Some((reason, message)) = stopped {
        let record = if total == 0 {
            ActualRecord::with_reason(test, "error", reason)
        } else {
            let mut record = ActualRecord::with_subtests(test, "error", &results);
            record.reason = Some(reason.to_string());
            record
        };
        let detail = Some(match message {
            Some(message) if !message.is_empty() => format!("({reason}: {message})"),
            _ => format!("({reason})"),
        });
        return OneOutcome {
            record,
            detail,
            failures: failed_subtests(&results),
        };
    }

    let passed = results.iter().filter(|r| r.passed()).count();
    if total == 0 {
        OneOutcome {
            record: ActualRecord::with_reason(test, "no-results", empty_reason),
            detail: Some("(harness ran but reported no subtests)".to_string()),
            failures: Vec::new(),
        }
    } else {
        let status = if passed == total { "pass" } else { "fail" };
        OneOutcome {
            record: ActualRecord::with_subtests(test, status, &results),
            detail: None,
            failures: failed_subtests(&results),
        }
    }
}

fn failed_subtests(results: &[script_runtime_api::TestResult]) -> Vec<String> {
    results
        .iter()
        .filter(|r| !r.passed())
        .map(|r| {
            let msg = r.message.as_deref().unwrap_or("");
            format!("        [{}] {} {msg}", r.status, r.name)
        })
        .collect()
}

#[cfg(test)]
mod outcome_tests {
    use super::*;

    #[test]
    fn global_harness_error_keeps_passing_subtests_without_passing_the_file() {
        let test = TestCase::single(
            PathBuf::from("encoding/probe.any.js"),
            "encoding/probe.any.js".into(),
        );
        let outcome = classify_results(
            &test,
            vec![script_runtime_api::TestResult {
                name: "assertion passed".into(),
                status: 0,
                message: None,
            }],
            Some(("harness-error", Some("uncaught global error".into()))),
            "harness-error",
        );

        assert_eq!(outcome.record.status, "error");
        assert_eq!(outcome.record.reason.as_deref(), Some("harness-error"));
        assert_eq!(outcome.record.subtests, Some((1, 1)));
        assert_eq!(outcome.failures.len(), 0);
        assert_eq!(
            outcome.detail.as_deref(),
            Some("(harness-error: uncaught global error)")
        );
    }
}

fn print_outcome(outcome: &OneOutcome, verbose: bool) {
    let record = &outcome.record;
    let name = &record.test;
    let detail = outcome.detail.as_deref().unwrap_or("");
    let (passed, total) = record.subtests.unwrap_or((0, 0));
    match record.status {
        "skip" => {
            if verbose {
                let reason = record.reason.as_deref().unwrap_or("");
                println!("SKIP  {reason:16} {name}");
            }
        },
        "error" => match record.reason.as_deref() {
            Some("fetch-load-failed") => println!("ERROR fetch   {name}"),
            Some("read-failed") => println!("ERROR read    {name}"),
            Some("panic") => println!("ERROR panic   {name}  {detail}"),
            _ => println!("ERROR {name}  {detail}"),
        },
        "no-results" => {
            if verbose {
                println!("NORES {name}  {detail}");
            }
        },
        "pass" => {
            if verbose {
                println!("PASS  {name}  ({passed}/{total})");
            }
        },
        _ => {
            println!("FAIL  {name}  ({passed}/{total} subtests)");
            if verbose {
                for line in &outcome.failures {
                    println!("{line}");
                }
            }
        },
    }
}

const RESULT_PREFIX: &str = "__thresult ";

fn encode_outcome(outcome: &OneOutcome) -> String {
    let record = &outcome.record;
    let mut value = serde_json::json!({
        "status": record.status,
        "reason": record.reason,
        "detail": outcome.detail,
        "failures": outcome.failures,
    });
    if let Some((passed, total)) = record.subtests {
        value["subtests_passed"] = passed.into();
        value["subtests_total"] = total.into();
    }
    if let Some(subtests) = &record.subtest_results {
        value["subtests"] = serde_json::Value::Array(
            subtests
                .iter()
                .map(|s| serde_json::json!({ "name": s.name, "status": s.status }))
                .collect(),
        );
    }
    format!("{RESULT_PREFIX}{value}")
}

fn decode_outcome(test: &TestCase, line: &str) -> Option<OneOutcome> {
    let value: serde_json::Value = serde_json::from_str(line.strip_prefix(RESULT_PREFIX)?).ok()?;
    let status = static_status(value.get("status")?.as_str()?);
    let subtest_results = value.get("subtests").and_then(|v| v.as_array()).map(|a| {
        a.iter()
            .filter_map(|s| {
                Some(ActualSubtest {
                    name: s.get("name")?.as_str()?.to_string(),
                    status: s.get("status")?.as_str()?.to_string(),
                })
            })
            .collect::<Vec<_>>()
    });
    let subtests = match (
        value.get("subtests_passed").and_then(|v| v.as_u64()),
        value.get("subtests_total").and_then(|v| v.as_u64()),
    ) {
        (Some(p), Some(t)) => Some((p as usize, t as usize)),
        _ => None,
    };
    Some(OneOutcome {
        record: ActualRecord {
            diagnostics: None,
            test: test.name().to_string(),
            status,
            reason: value
                .get("reason")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            subtests,
            subtest_results,
            others: Vec::new(),
        },
        detail: value
            .get("detail")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        failures: value
            .get("failures")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

pub(crate) fn testharness_one(args: &Args) {
    use std::io::Write;
    panic::set_hook(Box::new(|_| {}));

    let Some(path) = args.test_path.as_ref() else {
        eprintln!("testharness-one needs --test-path");
        std::process::exit(2);
    };
    let tests_root = Path::new(&args.tests_root);
    let testharness_js = match fs::read_to_string(tests_root.join("resources/testharness.js")) {
        Ok(s) => s,
        Err(_) => std::process::exit(2),
    };
    #[cfg(feature = "netfetch")]
    let server = setup_server(args);
    let test = TestCase::single(PathBuf::from(path), args.subset.clone());
    let mut ctx = RunCtx {
        testharness_js: &testharness_js,
        #[cfg(feature = "netfetch")]
        server: &server,
        nova_template: None,
    };
    let outcome = run_one(&test, args, &mut ctx);
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{}", encode_outcome(&outcome));
    let _ = out.flush();
}

fn run_isolated(tests: &[TestCase], args: &Args, server_base: Option<&str>) -> Vec<ActualRecord> {
    let Some(exe) = std::env::current_exe().ok() else {
        eprintln!("cannot locate the genet-wpt executable for worker isolation");
        std::process::exit(2);
    };
    let timeout = std::time::Duration::from_secs(args.timeout_secs);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let jobs = args.jobs.min(tests.len().max(1));
    println!(
        "testharness [{}]: {} files on {jobs} worker proc(s) (timeout {}s, drive deadline {}s)…",
        args.engine.label(),
        tests.len(),
        args.timeout_secs,
        args.drive_deadline_secs,
    );

    let mut collected: Vec<(usize, OneOutcome)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..jobs)
            .map(|_| {
                let exe = exe.as_path();
                let next = &next;
                scope.spawn(move || {
                    let mut out: Vec<(usize, OneOutcome)> = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= tests.len() {
                            break;
                        }
                        out.push((i, run_worker(&tests[i], args, exe, server_base, timeout)));
                    }
                    out
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    collected.sort_by_key(|(i, _)| *i);

    let mut actuals = Vec::with_capacity(collected.len());
    for (_, outcome) in &collected {
        print_outcome(outcome, args.verbose);
    }
    for (_, outcome) in collected {
        actuals.push(outcome.record);
    }
    actuals
}

fn run_worker(
    test: &TestCase,
    args: &Args,
    exe: &Path,
    server_base: Option<&str>,
    timeout: std::time::Duration,
) -> OneOutcome {
    let plain = |record: ActualRecord| OneOutcome {
        record,
        detail: None,
        failures: Vec::new(),
    };
    if test.kind != Kind::Testharness {
        return plain(ActualRecord::with_reason(test, "skip", "non-testharness"));
    }

    let mut command = std::process::Command::new(exe);
    command
        .arg("testharness-one")
        .arg(test.name())
        .arg("--test-path")
        .arg(test.path.as_os_str())
        .arg("--tests-root")
        .arg(&args.tests_root)
        .arg("--engine")
        .arg(args.engine.label())
        .arg("--wasm-runtime")
        .arg(args.wasm_runtime.name())
        .arg("--renderer")
        .arg(args.renderer.label())
        .arg("--drive-deadline")
        .arg(args.drive_deadline_secs.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    if !args.harness_gc {
        command.arg("--no-harness-gc");
    }
    if args.canvas_gpu {
        command.arg("--canvas-gpu");
    }
    if let Some(base) = server_base {
        command.arg("--server-base").arg(base);
    }
    if let Some(base) = &args.server_https_base {
        command.arg("--server-https-base").arg(base);
    }
    if let Some(base) = &args.server_h2_base {
        command.arg("--server-h2-base").arg(base);
    }
    let Ok(mut child) = command.spawn() else {
        return OneOutcome {
            record: ActualRecord::with_reason(test, "error", "worker-spawn-failed"),
            detail: Some("(cannot spawn worker)".to_string()),
            failures: Vec::new(),
        };
    };

    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut text = String::new();
        if let Some(so) = stdout.as_mut() {
            let _ = so.read_to_string(&mut text);
        }
        text
    });

    let start = std::time::Instant::now();
    let mut killed = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {},
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            killed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let text = reader.join().unwrap_or_default();
    if let Some(outcome) = text
        .lines()
        .rev()
        .find(|l| l.starts_with(RESULT_PREFIX))
        .and_then(|l| decode_outcome(test, l))
    {
        return outcome;
    }
    if killed {
        return OneOutcome {
            record: ActualRecord::with_reason(test, "error", "hang-killed"),
            detail: Some(format!("(killed after {}s)", timeout.as_secs())),
            failures: Vec::new(),
        };
    }
    OneOutcome {
        record: ActualRecord::with_reason(test, "error", "worker-crashed"),
        detail: Some("(worker died without reporting)".to_string()),
        failures: Vec::new(),
    }
}

#[cfg(all(test, feature = "netfetch"))]
mod phase_c_document_encoding_fixtures {
    use super::*;
    const HARNESS: &str = r#"
var tests=[],results=[],complete=[];
function setup(){}
function add_result_callback(f){results.push(f)}
function add_completion_callback(f){complete.push(f)}
function assert_true(v,m){if(!v)throw new Error(m||'assert_true')}
function test(f,name){var t={name:name,status:0,message:null};try{f()}catch(e){t.status=1;t.message=String(e)}tests.push(t);for(var i=0;i<results.length;i++)results[i](t)}
addEventListener('load',function(){for(var i=0;i<complete.length;i++)complete[i](tests.slice(),{status:0,message:null})});
"#;
    fn args(engine: harness::Engine) -> Args {
        Args {
            command: "testharness".into(),
            subset: String::new(),
            tests_root: env!("CARGO_MANIFEST_DIR").into(),
            suite: None,
            manifest: None,
            verbose: false,
            engine,
            wasm_runtime: genet_wasm::RuntimeKind::default(),
            renderer: ReftestRenderer::Livery,
            device_scale: 1.0,
            canvas_gpu: false,
            server_base: None,
            server_https_base: None,
            server_h2_base: None,
            spawn_server: false,
            timeout_secs: 30,
            drive_deadline_secs: 15,
            harness_gc: true,
            in_process: true,
            jobs: 1,
            runs: 1,
            test_path: None,
            worklist_out: None,
            walk_discovery: true,
            expectations: None,
            write_expectations: None,
            expectation_policy: ExpectationPolicy::Exact,
            write_table_ledger: None,
            reference_verification: None,
            reftest_results: vec![],
            testharness_results: vec![],
            write_conformance: None,
            conformance_baseline: None,
            allow_incomplete_conformance: false,
            allow_unpinned_conformance_inputs: false,
        }
    }
    fn test_case(page: &str) -> TestCase {
        TestCase {
            path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(page),
            url: page.into(),
            kind: Kind::Testharness,
            refs: vec![],
            long_timeout: false,
            from_manifest: false,
        }
    }
    fn run_initial(engine: harness::Engine, template: bool) {
        let mut server = mockito::Server::new();
        let blank = server
            .mock("GET", "/common/blank.html")
            .with_status(200)
            .with_body("")
            .create();
        let sj = server.mock("GET","/sj.html").with_status(200).with_header("Content-Type","text/html;charset=shift_jis")
            .with_body(b"<meta charset=utf-8><input id=v value='\x82\xA0'><script>test(function(){assert_true(document.getElementById('v').value==='\\u3042','initial bytes')},'bytes');test(function(){assert_true(document.characterSet==='Shift_JIS','parser-time charset')},'charset')</script>").expect(1).create();
        let kr = server.mock("GET","/kr.html").with_status(200).with_header("Content-Type","text/html;charset=euc-kr")
            .with_body(b"<input id=v value='\xB0\xA1'><script>test(function(){assert_true(document.getElementById('v').value==='\\uAC00','initial bytes')},'bytes');test(function(){assert_true(document.characterSet==='EUC-KR','parser-time charset')},'charset')</script>").expect(1).create();
        let unicode = server.mock("GET","/utf8.html").with_status(200).with_header("Content-Type","text/html;charset=utf-8")
            .with_body("<meta charset=shift_jis><input id=v value='é'><script>test(function(){assert_true(document.getElementById('v').value==='é','fresh UTF8 bytes')},'bytes');test(function(){assert_true(document.characterSet==='UTF-8','fresh charset')},'charset')</script>").expect(1).create();
        let server_ctx = Some(net::ServerCtx::connect(server.url()).unwrap());
        let args = args(engine);
        let mut nova = template
            .then(|| harness::NovaHarnessTemplate::new(HARNESS).expect("snapshot template"));
        let mut ctx = RunCtx {
            testharness_js: HARNESS,
            server: &server_ctx,
            nova_template: nova.as_mut(),
        };
        let outcomes = ["sj.html", "kr.html", "utf8.html"]
            .map(|page| run_one(&test_case(page), &args, &mut ctx));
        let actual = outcomes
            .iter()
            .map(|outcome| {
                (
                    outcome.record.status,
                    outcome.record.subtests,
                    outcome.failures.clone(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual
                .iter()
                .map(|(status, count, _)| (*status, *count))
                .collect::<Vec<_>>(),
            vec![
                ("pass", Some((2, 2))),
                ("pass", Some((2, 2))),
                ("pass", Some((2, 2)))
            ],
            "actual run_one initial loader/harness: {actual:?}"
        );
        blank.assert();
        sj.assert();
        kr.assert();
        unicode.assert();
    }
    #[test]
    fn phase_c_document_encoding_wpt_run_one_initial_boa() {
        run_initial(harness::Engine::Boa, false);
    }
    #[test]
    fn phase_c_document_encoding_wpt_run_one_initial_nova() {
        run_initial(harness::Engine::Nova, false);
    }
    #[test]
    fn phase_c_document_encoding_wpt_run_one_nova_template_sources() {
        run_initial(harness::Engine::Nova, true);
    }
}
