use super::*;

pub(crate) struct Args {
    pub(crate) command: String,
    pub(crate) subset: String,
    pub(crate) tests_root: String,
    pub(crate) suite: Option<SuiteRan>,
    pub(crate) manifest: Option<PathBuf>,
    pub(crate) verbose: bool,
    pub(crate) engine: harness::Engine,
    pub(crate) wasm_runtime: genet_wasm::RuntimeKind,
    pub(crate) renderer: ReftestRenderer,
    pub(crate) device_scale: f32,
    pub(crate) server_base: Option<String>,
    pub(crate) server_https_base: Option<String>,
    pub(crate) server_h2_base: Option<String>,
    pub(crate) spawn_server: bool,
    pub(crate) timeout_secs: u64,
    pub(crate) drive_deadline_secs: u64,
    pub(crate) harness_gc: bool,
    pub(crate) canvas_gpu: bool,
    pub(crate) in_process: bool,
    pub(crate) jobs: usize,
    pub(crate) runs: usize,
    pub(crate) test_path: Option<String>,
    pub(crate) worklist_out: Option<String>,
    pub(crate) walk_discovery: bool,
    pub(crate) expectations: Option<String>,
    pub(crate) write_expectations: Option<String>,
    pub(crate) expectation_policy: ExpectationPolicy,
    pub(crate) write_table_ledger: Option<PathBuf>,
    pub(crate) reference_verification: Option<PathBuf>,
    pub(crate) reftest_results: Vec<PathBuf>,
    pub(crate) testharness_results: Vec<PathBuf>,
    pub(crate) write_conformance: Option<PathBuf>,
    pub(crate) conformance_baseline: Option<PathBuf>,
    pub(crate) allow_incomplete_conformance: bool,
    pub(crate) allow_unpinned_conformance_inputs: bool,
}

pub(crate) fn parse_args() -> Result<Args, String> {
    let mut command = None;
    let mut subset = None;
    let mut tests_root = None;
    let mut manifest = None;
    let mut verbose = false;
    let mut engine = harness::Engine::default();
    let mut wasm_runtime = genet_wasm::RuntimeKind::default();
    let mut renderer = ReftestRenderer::Livery;
    let mut device_scale = 1.0f32;
    let mut server_base = None;
    let mut server_https_base = None;
    let mut server_h2_base = None;
    let mut spawn_server = false;
    let mut timeout_secs = 30u64;
    let mut drive_deadline_secs = 15u64;
    let mut harness_gc = true;
    let mut canvas_gpu = false;
    let mut in_process = false;
    let mut jobs = 1usize;
    let mut runs = varies::RUNS;
    let mut test_path = None;
    let mut worklist_out = None;
    let mut walk_discovery = false;
    let mut expectations = None;
    let mut write_expectations = None;
    let mut expectation_policy = ExpectationPolicy::Exact;
    let mut write_table_ledger = None;
    let mut reference_verification = None;
    let mut reftest_results = Vec::new();
    let mut testharness_results = Vec::new();
    let mut write_conformance = None;
    let mut conformance_baseline = None;
    let mut allow_incomplete_conformance = false;
    let mut allow_unpinned_conformance_inputs = false;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--manifest" => {
                manifest = Some(PathBuf::from(it.next().ok_or("--manifest needs a path")?));
            },
            "--tests-root" => {
                tests_root = Some(it.next().ok_or("--tests-root needs a value")?);
            },
            "--engine" => {
                let v = it.next().ok_or("--engine needs a value (boa | nova)")?;
                engine = harness::Engine::parse(&v)
                    .ok_or_else(|| format!("unknown engine: {v} (expected boa | nova)"))?;
            },
            "--wasm-runtime" => {
                let v = it.next().ok_or("--wasm-runtime needs a value")?;
                wasm_runtime = genet_wasm::RuntimeKind::from_name(&v).ok_or_else(|| {
                    let known: Vec<_> = genet_wasm::RuntimeKind::ALL
                        .iter()
                        .map(|kind| kind.name())
                        .collect();
                    format!(
                        "this build has no WebAssembly runtime {v} (it has {})",
                        known.join(" | ")
                    )
                })?;
            },
            "--renderer" => {
                let value = it.next().ok_or("--renderer needs a value (livery)")?;
                renderer = ReftestRenderer::parse(&value)
                    .ok_or_else(|| format!("unknown renderer: {value} (expected livery)"))?;
            },
            "--device-scale" => {
                let value = it
                    .next()
                    .ok_or("--device-scale needs a positive finite number")?;
                device_scale = value
                    .parse()
                    .map_err(|_| format!("invalid --device-scale: {value}"))?;
                if !device_scale.is_finite() || device_scale <= 0.0 {
                    return Err(format!(
                        "invalid --device-scale: {value} (expected a positive finite number)"
                    ));
                }
            },
            "--server-base" => {
                server_base = Some(it.next().ok_or("--server-base needs a URL")?);
            },
            "--server-https-base" => {
                server_https_base = Some(it.next().ok_or("--server-https-base needs a URL")?);
            },
            "--server-h2-base" => {
                server_h2_base = Some(it.next().ok_or("--server-h2-base needs a URL")?);
            },
            "--spawn-server" => spawn_server = true,
            "--timeout" => {
                let v = it.next().ok_or("--timeout needs a value (seconds)")?;
                timeout_secs = v.parse().map_err(|_| format!("invalid --timeout: {v}"))?;
            },
            "--drive-deadline" => {
                let v = it
                    .next()
                    .ok_or("--drive-deadline needs a value (seconds)")?;
                drive_deadline_secs =
                    v.parse().ok().filter(|s| *s > 0).ok_or_else(|| {
                        format!("invalid --drive-deadline: {v} (expected 1 or more)")
                    })?;
            },
            "--no-harness-gc" => harness_gc = false,
            "--canvas-gpu" => canvas_gpu = true,
            "--in-process" => in_process = true,
            "--jobs" => {
                let v = it.next().ok_or("--jobs needs a value")?;
                jobs = v
                    .parse()
                    .ok()
                    .filter(|j| *j > 0)
                    .ok_or_else(|| format!("invalid --jobs: {v} (expected 1 or more)"))?;
            },
            "--runs" => {
                let v = it.next().ok_or("--runs needs a value")?;
                runs = v
                    .parse()
                    .ok()
                    .filter(|j| *j > 0)
                    .ok_or_else(|| format!("invalid --runs: {v} (expected 1 or more)"))?;
            },
            "--test-path" => {
                test_path = Some(it.next().ok_or("--test-path needs a path")?);
            },
            "--worklist-out" => {
                worklist_out = Some(it.next().ok_or("--worklist-out needs a path")?);
            },
            "--walk-discovery" => walk_discovery = true,
            "--expectations" => {
                expectations = Some(it.next().ok_or("--expectations needs a path")?);
            },
            "--write-expectations" => {
                write_expectations = Some(it.next().ok_or("--write-expectations needs a path")?);
            },
            "--expectation-policy" => {
                let value = it
                    .next()
                    .ok_or("--expectation-policy needs a value (exact | opt-in)")?;
                expectation_policy = ExpectationPolicy::parse(&value).ok_or_else(|| {
                    format!("unknown expectation policy: {value} (expected exact | opt-in)")
                })?;
            },
            "--write-table-ledger" => {
                write_table_ledger = Some(PathBuf::from(
                    it.next().ok_or("--write-table-ledger needs a path")?,
                ));
            },
            "--reference-verification" => {
                reference_verification = Some(PathBuf::from(
                    it.next().ok_or("--reference-verification needs a path")?,
                ));
            },
            "--reftest-results" => {
                reftest_results.push(PathBuf::from(
                    it.next().ok_or("--reftest-results needs a path")?,
                ));
            },
            "--testharness-results" => {
                testharness_results.push(PathBuf::from(
                    it.next().ok_or("--testharness-results needs a path")?,
                ));
            },
            "--write-conformance" => {
                write_conformance = Some(PathBuf::from(
                    it.next().ok_or("--write-conformance needs a path")?,
                ));
            },
            "--conformance-baseline" => {
                conformance_baseline = Some(PathBuf::from(
                    it.next().ok_or("--conformance-baseline needs a path")?,
                ));
            },
            "--allow-incomplete-conformance" => allow_incomplete_conformance = true,
            "--allow-unpinned-conformance-inputs" => {
                allow_unpinned_conformance_inputs = true;
            },
            "-v" | "--verbose" => verbose = true,
            "-h" | "--help" => return Err(usage()),
            _ if arg.starts_with('-') => return Err(format!("unknown flag: {arg}\n{}", usage())),
            _ if command.is_none() => command = Some(arg),
            _ if subset.is_none() => subset = Some(arg),
            _ => return Err(format!("unexpected argument: {arg}\n{}", usage())),
        }
    }
    let command = command.ok_or_else(usage)?;
    let tests_root = match tests_root {
        Some(root) => root,
        None => {
            let suite = suite::web_tests().map_err(|error| error.to_string())?;
            suite.folder().display().to_string()
        },
    };
    Ok(Args {
        command,
        subset: subset.unwrap_or_default(),
        tests_root,
        suite: None,
        manifest,
        verbose,
        engine,
        wasm_runtime,
        renderer,
        device_scale,
        server_base,
        server_https_base,
        server_h2_base,
        spawn_server,
        timeout_secs,
        drive_deadline_secs,
        harness_gc,
        canvas_gpu,
        in_process,
        jobs,
        runs,
        test_path,
        worklist_out,
        walk_discovery,
        expectations,
        write_expectations,
        expectation_policy,
        write_table_ledger,
        reference_verification,
        reftest_results,
        testharness_results,
        write_conformance,
        conformance_baseline,
        allow_incomplete_conformance,
        allow_unpinned_conformance_inputs,
    })
}

pub(crate) fn usage() -> String {
    "\
genet-wpt - genet-native web-platform-tests runner (phase 1: crash-smoke)

Usage:
    genet-wpt list        <subset>   enumerate + classify tests in a subset
    genet-wpt run         <subset>   crash-smoke a subset (parse + layout)
    genet-wpt reftest     <subset>   render + pixel-compare reftests (needs a GPU)
    genet-wpt dump        <subset>   render each reftest and its reference to PNGs
    genet-wpt testharness <subset>   run testharness.js tests + collect results (Boa)
    genet-wpt manifest    <subset>   enumerate from MANIFEST.json (authoritative; H1)
    genet-wpt conformance <subset>   join exact results to the manifest; report absolute totals
    genet-wpt compare     <subset>   run each testharness test on Boa + Nova, diff (H2b)
    genet-wpt test262     <subset>   run test262 on Boa + Nova, diff = Nova's worklist

Options:
    --manifest <path>    use this WPT manifest for discovery and result provenance
    --tests-root <dir>   tests root (default: wpt/tests in paredros, which
                         is beside Genet's main checkout or named by PAREDROS_DIR)
    --timeout <secs>     per-test worker timeout (default: 30) for `test262` and
                         for the `testharness` worker subprocesses
    --drive-deadline <secs>
                         per-test testharness drive-loop deadline (default: 15)
    --no-harness-gc      do not run a GC tick inside the testharness drive loop
    --canvas-gpu         give element canvases GPU surfaces (testharness)
    --in-process         run `testharness` tests without worker isolation
    --jobs <n>           `testharness` or `test262` workers in flight (default: 1)
    --worklist-out <f>   write the full `test262` Nova-gap + timeout list to <f>
    --walk-discovery     use the legacy directory walk instead of MANIFEST.json
    --expectations <f>   fail if testharness results differ from JSON expectations
    --write-expectations <f>
                         write current testharness results as JSON expectations
    --runs <n>           how many times a test runs, at most, when it differs from
                         its expectation (default: 5). One whose outcomes differ
                         varies, and counts as neither pass nor fail
    --expectation-policy <exact|opt-in>
                         policy for --write-expectations (default: exact)
    --write-table-ledger <f>
                         write Livery reftest table-dispatch counters
    --reference-verification <f>
                         override the checked-in reference-verification map
    --reftest-results <f>
                         add an exact reftest result file to `conformance`
    --testharness-results <f>
                         add an exact testharness result file to `conformance`
    --write-conformance <f>
                         write deterministic absolute conformance JSON
    --conformance-baseline <f>
                         print aggregate deltas from a prior conformance report
    --allow-incomplete-conformance
                         permit missing hostable tests in a diagnostic report
    --allow-unpinned-conformance-inputs
                         permit legacy result maps only in a diagnostic report
    --engine <name>      testharness JS engine: boa (default) | nova
    --wasm-runtime <name>
                         what runs WebAssembly: wasmi (default) | wasmtime
                         (wasmtime needs --features wasmtime)
    --renderer <name>    style/render route: livery (default)
    --device-scale <n>   device pixels per CSS pixel for reftest/dump (default: 1)
    --server-base <url>  run testharness against a live `wpt serve` at <url>
                         (server mode; needs --features netfetch)
    --server-https-base <url>
                         origin serving `.https.` tests in server mode
                         (default: the --server-base host on port 8443)
    --server-h2-base <url>
                         origin serving `.h2.` tests in server mode
                         (default: unset, `.h2.` tests stay on --server-base)
    --spawn-server       spawn + tear down a `wpt serve` for the run
                         (server mode; needs --features netfetch)
    -v, --verbose        print every test, not just failures
    -h, --help

<subset> is a directory or file beneath the tests root, e.g.
    genet-wpt run css/CSS2/floats
    genet-wpt run dom/nodes/Element-classList.html"
        .to_string()
}
