use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use genet_livery::{
    table_block::TableBlockSkip,
    table_shadow::{TableShadowLedger, TableShadowSkip},
};
use genet_scripted_dom::document_format::DocumentFormat;
use genet_scripted_dom::html_encoding::{DecodedHtmlDocument, decode_html_document};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName};
use script_engine_api::ScriptEngine;

mod args;
mod disk_fetch;
mod expectations;
#[cfg(feature = "netfetch")]
mod net;
mod reftest;
mod test262_cmd;
mod testharness;
#[cfg(test)]
mod tests;

use args::*;
use expectations::*;
use reftest::*;
use test262_cmd::*;
use testharness::*;

mod conformance;
mod harness;
mod manifest;
mod render;
mod sheet_fetch;
mod test262;
mod testdriver;
#[cfg(all(test, feature = "webgl-tests"))]
mod webgl_census;
mod worker_helper;

const VIEWPORT_W: f32 = 800.0;
const VIEWPORT_H: f32 = 600.0;
const REFTEST_W: u32 = 800;
const REFTEST_H: u32 = 600;

const FUZZ_FLOOR_DIFF: u16 = 1;

fn fuzz_floor_pixels(viewport: render::RenderViewport) -> u64 {
    let (width, height) = viewport.device_size();
    (width as u64 * height as u64) / 100
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Reference,
    Manual,
    Reftest,
    PrintReftest,
    Crashtest,
    Testharness,
    Load,
}

impl Kind {
    fn from_manifest(kind: manifest::TestKind) -> Kind {
        match kind {
            manifest::TestKind::Testharness => Kind::Testharness,
            manifest::TestKind::Reftest => Kind::Reftest,
            manifest::TestKind::PrintReftest => Kind::PrintReftest,
            manifest::TestKind::Crashtest => Kind::Crashtest,
            manifest::TestKind::Manual
            | manifest::TestKind::Visual
            | manifest::TestKind::Aamtest
            | manifest::TestKind::Test262
            | manifest::TestKind::ConformanceChecker
            | manifest::TestKind::Wdspec => Kind::Manual,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::Reference => "reference",
            Kind::Manual => "manual",
            Kind::Reftest => "reftest",
            Kind::PrintReftest => "print-reftest",
            Kind::Crashtest => "crashtest",
            Kind::Testharness => "testharness",
            Kind::Load => "load",
        }
    }

    fn runs_in_phase1(self) -> bool {
        !matches!(self, Kind::Reference | Kind::Manual)
    }
}

fn is_html(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("html" | "htm" | "xht" | "xhtml")
    )
}

fn disk_content_type(path: &Path) -> &'static str {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    match extension.to_ascii_lowercase().as_str() {
        "xht" | "xhtm" | "xhtml" => "application/xhtml+xml",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        _ => "text/html",
    }
}

fn is_xml_path(path: &Path) -> bool {
    !DocumentFormat::from_content_type(Some(disk_content_type(path))).is_html()
}

fn classify(path: &Path, contents: &str, has_references: bool) -> Kind {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let path_str = path.to_string_lossy().replace('\\', "/");

    if has_references {
        return Kind::Reftest;
    }
    if stem.ends_with("-ref")
        || stem.ends_with(".ref")
        || stem.starts_with("ref-")
        || path_str.contains("/reference/")
    {
        return Kind::Reference;
    }
    if stem.ends_with("-manual") {
        return Kind::Manual;
    }
    if path_str.contains("/crashtests/") || stem.ends_with("-crash") {
        return Kind::Crashtest;
    }
    if contents.contains("testharness.js") {
        return Kind::Testharness;
    }
    Kind::Load
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed,
    Skipped,
    ReadError,
}

#[derive(Clone)]
struct TestCase {
    path: PathBuf,
    url: String,
    kind: Kind,
    refs: Vec<manifest::Reference>,
    long_timeout: bool,
    from_manifest: bool,
}

impl TestCase {
    fn from_walk(path: PathBuf, tests_root: &str) -> TestCase {
        let contents = fs::read(&path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let url = rel(&path, tests_root);
        let refs = if contents.contains("match") {
            source_references(&format!("http://web-platform.test/{url}"), &contents)
        } else {
            Vec::new()
        };
        let kind = classify(&path, &contents, !refs.is_empty());
        let long_timeout = source_has_long_timeout(&contents);
        TestCase {
            url,
            path,
            kind,
            refs,
            long_timeout,
            from_manifest: false,
        }
    }

    fn from_manifest(test: manifest::ManifestTest, tests_root: &Path) -> Option<TestCase> {
        if test.is_unhostable_variant() {
            return None;
        }
        let source_path = strip_url_path(&test.source_path);
        if source_path.is_empty() {
            return None;
        }
        let path = tests_root.join(&source_path);
        Some(TestCase {
            path,
            url: normalize_test_url(&test.url),
            kind: Kind::from_manifest(test.kind),
            refs: test.refs,
            long_timeout: test.long_timeout,
            from_manifest: true,
        })
    }

    fn single(path: PathBuf, url: String) -> TestCase {
        let long_timeout = source_has_long_timeout_file(&path);
        TestCase {
            path,
            url: normalize_test_url(&url),
            kind: Kind::Testharness,
            refs: Vec::new(),
            long_timeout,
            from_manifest: true,
        }
    }

    fn name(&self) -> &str {
        &self.url
    }

    fn disk_doc_url(&self) -> String {
        format!("http://web-platform.test/{}", self.url)
    }
}

fn source_has_long_timeout_file(path: &Path) -> bool {
    fs::read_to_string(path)
        .ok()
        .is_some_and(|source| source_has_long_timeout(&source))
}

fn source_has_long_timeout(source: &str) -> bool {
    let mut in_block = false;
    for line in source.lines() {
        let t = line.trim();
        if in_block {
            if t.contains("*/") {
                in_block = false;
            }
            continue;
        }
        if t.starts_with("/*") {
            in_block = !t.contains("*/");
            continue;
        }
        let meta = t
            .strip_prefix("// META:")
            .or_else(|| t.strip_prefix("<!-- META:"));
        if let Some(meta) = meta {
            if meta
                .trim()
                .trim_end_matches("-->")
                .trim()
                .eq("timeout=long")
            {
                return true;
            }
            continue;
        }
        if t.is_empty() || t.starts_with("//") || t.starts_with("<!--") {
            continue;
        }
        break;
    }
    false
}

fn normalize_test_url(url: &str) -> String {
    url.trim_start_matches('/').replace('\\', "/")
}

fn strip_url_path(url_or_path: &str) -> &str {
    url_or_path
        .trim_start_matches('/')
        .split(['#', '?'])
        .next()
        .unwrap_or(url_or_path)
}

type FuzzyRange = ((u16, u16), (u64, u64));

fn manifest_fuzzy_range(fuzzy: Option<((u32, u32), (u32, u32))>) -> Option<FuzzyRange> {
    fuzzy.and_then(|((diff_lo, diff_hi), (total_lo, total_hi))| {
        (diff_lo <= diff_hi && total_lo <= total_hi).then_some((
            (
                diff_lo.min(u32::from(u16::MAX)) as u16,
                diff_hi.min(u32::from(u16::MAX)) as u16,
            ),
            (u64::from(total_lo), u64::from(total_hi)),
        ))
    })
}

fn smoke_test(test: &TestCase) -> (Kind, Outcome) {
    let kind = test.kind;
    if !kind.runs_in_phase1() {
        return (kind, Outcome::Skipped);
    }
    let html = match load_test_document_disk(test) {
        TestHtml::Html(html) => html,
        TestHtml::Skip(_) => return (kind, Outcome::Skipped),
        TestHtml::ReadError => return (kind, Outcome::ReadError),
    };

    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        let document = harness::parse_doc(&html);
        let sheets = genet_document_resources::ResolvedDocumentResources::discover(&document, None)
            .stylesheets
            .into_iter()
            .map(|sheet| sheet.text)
            .collect::<Vec<_>>();
        let sheet_refs: Vec<&str> = sheets.iter().map(String::as_str).collect();
        let mut session = genet_livery::LiveryDocument::new(
            document,
            genet_livery::StyleSet::cambium(&sheet_refs),
            genet_livery::Device::screen(VIEWPORT_W, VIEWPORT_H),
        );
        let _ = session.frame(VIEWPORT_W as u32, VIEWPORT_H as u32);
    }));

    (
        kind,
        if result.is_ok() {
            Outcome::Passed
        } else {
            Outcome::Failed
        },
    )
}

fn is_any_js(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with(".any.js") || name.ends_with(".window.js") || name.ends_with(".worker.js")
}

fn collect(root: &Path, out: &mut Vec<PathBuf>) {
    if root.is_file() {
        if is_html(root) || is_any_js(root) {
            out.push(root.to_path_buf());
        }
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("tools" | "support")
            ) || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            collect(&path, out);
        } else if is_html(&path) || is_any_js(&path) {
            out.push(path);
        }
    }
}

fn synthesize_any_js(path: &Path, variant_url: Option<&str>, long_timeout: bool) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    if name.ends_with(".worker.js") {
        return None;
    }
    let src = fs::read_to_string(path).ok()?;
    let (scripts, globals) = harness::meta_directives(&src);
    let window_ok = globals.as_deref().is_none_or(|g| {
        g.split(',').any(|tok| {
            matches!(tok.trim(), "window" | "default") || tok.trim().starts_with("window")
        })
    });
    if name.ends_with(".any.js") && !window_ok {
        return None;
    }
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8>\n\
         <script>self.GLOBAL={isWindow:function(){return true;},isWorker:function(){return false;},isShadowRealm:function(){return false;}};</script>\n\
         <script src=\"/resources/testharness.js\"></script>\n\
         <script src=\"/resources/testharnessreport.js\"></script>\n\
         <div id=log></div>\n",
    );
    if long_timeout {
        html.insert_str(
            html.find('\n').map_or(html.len(), |i| i + 1),
            "<meta name=\"timeout\" content=\"long\">\n",
        );
    }
    for s in scripts {
        html.push_str(&format!("<script src=\"{s}\"></script>\n"));
    }
    let query = variant_url
        .and_then(|u| {
            u.split_once('?')
                .map(|(_, q)| q.split('#').next().unwrap_or(q))
        })
        .filter(|q| !q.is_empty());
    let test_src = match query {
        Some(q) => format!("{name}?{q}"),
        None => name.to_string(),
    };
    let kind = match variant_url {
        Some(url) if url.contains(".window-module.") => " type=\"module\"",
        _ => "",
    };
    html.push_str(&format!("<script{kind} src=\"{test_src}\"></script>\n"));
    Some(html)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ExpectationPolicy {
    #[default]
    Exact,
    OptIn,
}

impl ExpectationPolicy {
    fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "exact" => Some(Self::Exact),
            "opt-in" | "optin" => Some(Self::OptIn),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::OptIn => "opt-in",
        }
    }
}

fn main() {
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(real_main)
        .expect("failed to spawn runner thread");
    if handle.join().is_err() {
        std::process::exit(101);
    }
}

fn real_main() {
    let mut args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        },
    };
    if !matches!(args.command.as_str(), "test262-one" | "testharness-one") {
        args.tests_commit = announce_tests(Path::new(&args.tests_root));
    }

    harness::set_drive_deadline_secs(args.drive_deadline_secs);
    harness::set_harness_gc(args.harness_gc);
    harness::set_canvas_gpu(args.canvas_gpu);
    if let Err(error) = genet_wasm::set_default_runtime(args.wasm_runtime) {
        eprintln!(
            "cannot run WebAssembly on {}: {error}",
            args.wasm_runtime.name()
        );
        std::process::exit(2);
    }

    if args.command == "bench" {
        harness::bench(&args.tests_root);
        return;
    }

    if args.command == "manifest" {
        manifest_list(&args);
        return;
    }

    if args.command == "conformance" {
        conformance_cmd(&args);
        return;
    }

    if args.command == "test262" {
        test262_cmd(&args);
        return;
    }
    if args.command == "test262-one" {
        test262_one(&args);
        return;
    }
    if args.command == "testharness-one" {
        testharness_one(&args);
        return;
    }

    if !args.reftest_results.is_empty()
        || !args.testharness_results.is_empty()
        || args.write_conformance.is_some()
        || args.conformance_baseline.is_some()
        || args.allow_incomplete_conformance
        || args.allow_unpinned_conformance_inputs
    {
        eprintln!("conformance result flags are supported only for `conformance`");
        std::process::exit(2);
    }

    if (args.expectations.is_some() || args.write_expectations.is_some())
        && !matches!(args.command.as_str(), "testharness" | "reftest")
    {
        eprintln!(
            "--expectations / --write-expectations are supported for `testharness` and `reftest`"
        );
        std::process::exit(2);
    }

    if args.expectation_policy != ExpectationPolicy::Exact && args.write_expectations.is_none() {
        eprintln!("--expectation-policy is used only with --write-expectations");
        std::process::exit(2);
    }

    if args.write_table_ledger.is_some()
        && !(args.command == "reftest" && args.renderer == ReftestRenderer::Livery)
    {
        eprintln!("--write-table-ledger requires `reftest --renderer livery`");
        std::process::exit(2);
    }

    if args.reference_verification.is_some() && args.command != "reftest" {
        eprintln!("--reference-verification is supported only for `reftest`");
        std::process::exit(2);
    }

    let (mut tests, matched_manifest_entries) = discover_tests(&args);
    if tests.is_empty() {
        if matched_manifest_entries
            && args.write_expectations.is_some()
            && matches!(args.command.as_str(), "reftest" | "testharness")
        {
            finish_expectations(&args, &args.command, &[]);
            return;
        }
        eprintln!(
            "no runnable tests found for '{}' under {}",
            if args.subset.is_empty() {
                "<all>"
            } else {
                &args.subset
            },
            args.tests_root
        );
        std::process::exit(1);
    }

    if let Some(path) = &args.expectations {
        let expectations = match load_expectations(path) {
            Ok(expectations) => expectations,
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            },
        };
        if expectations.policy == ExpectationPolicy::OptIn {
            retain_opted_in_tests(&mut tests, &expectations);
            if args.verbose {
                println!(
                    "expectations: opt-in policy selected {} test(s)",
                    tests.len()
                );
            }
        }
    }

    match args.command.as_str() {
        "list" => list(&tests, &args),
        "run" => run(&tests, &args),
        "reftest" => reftest(&tests, &args),
        "dump" => dump(&tests, &args),
        "testharness" => testharness(&tests, &args),
        "compare" => compare(&tests, &args),
        other => {
            eprintln!("unknown command: {other}\n{}", usage());
            std::process::exit(2);
        },
    }
}

fn announce_tests(tests_root: &Path) -> Option<String> {
    match genet_web_tests::commit(tests_root) {
        Ok(commit) => {
            eprintln!("web tests: {} at commit {commit}", tests_root.display());
            Some(commit)
        },
        Err(error) => {
            eprintln!(
                "web tests: {}, commit unknown ({error})",
                tests_root.display()
            );
            None
        },
    }
}

fn conformance_cmd(args: &Args) {
    if args.walk_discovery {
        eprintln!("`conformance` requires manifest discovery");
        std::process::exit(2);
    }
    if args.expectations.is_some() || args.write_expectations.is_some() {
        eprintln!(
            "`conformance` reads exact result files; use --reftest-results and \
             --testharness-results"
        );
        std::process::exit(2);
    }
    let path = manifest_path(args);
    let manifest_sha256 = match conformance::sha256_file(&path) {
        Ok(digest) => digest,
        Err(error) => {
            eprintln!(
                "cannot fingerprint WPT manifest {}: {error}",
                path.display()
            );
            std::process::exit(1);
        },
    };
    let manifest = match manifest::Manifest::load(&path) {
        Ok(manifest) => manifest,
        Err(error) => {
            eprintln!("cannot load WPT manifest {}: {error}", path.display());
            std::process::exit(1);
        },
    };
    let tests = manifest.tests_under(&args.subset);
    if tests.is_empty() {
        eprintln!(
            "no manifest tests found for '{}'",
            if args.subset.is_empty() {
                "<all>"
            } else {
                &args.subset
            }
        );
        std::process::exit(1);
    }
    let report = match conformance::build_report(
        &tests,
        conformance::ReportInputs {
            subset: &args.subset,
            renderer: args.renderer.label(),
            testharness_engine: args.engine.label(),
            manifest_sha256: &manifest_sha256,
            reftest_results: &args.reftest_results,
            testharness_results: &args.testharness_results,
            allow_incomplete: args.allow_incomplete_conformance,
            allow_unpinned: args.allow_unpinned_conformance_inputs,
        },
    ) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("conformance report failed: {error}");
            std::process::exit(1);
        },
    };
    println!("{}", report.human_summary());
    if let Some(path) = &args.write_conformance {
        if let Err(error) = report.write(path) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        println!("conformance report written to {}", path.display());
    }
    if let Some(path) = &args.conformance_baseline {
        let baseline = match conformance::ConformanceReport::read(path) {
            Ok(report) => report,
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            },
        };
        match report.delta_from(&baseline) {
            Ok(delta) => println!("{delta}"),
            Err(error) => {
                eprintln!("cannot compare conformance reports: {error}");
                std::process::exit(1);
            },
        }
    }
}

fn manifest_path(args: &Args) -> PathBuf {
    if let Some(manifest) = &args.manifest {
        return manifest.clone();
    }
    Path::new(&args.tests_root)
        .parent()
        .map(|p| p.join("meta/MANIFEST.json"))
        .unwrap_or_else(|| PathBuf::from("MANIFEST.json"))
}

fn discover_tests(args: &Args) -> (Vec<TestCase>, bool) {
    let tests_root = Path::new(&args.tests_root);
    if args.walk_discovery {
        let root = tests_root.join(&args.subset);
        if !root.exists() {
            eprintln!("subset path does not exist: {}", root.display());
            std::process::exit(2);
        }
        let mut paths = Vec::new();
        collect(&root, &mut paths);
        let tests = paths
            .into_iter()
            .map(|path| TestCase::from_walk(path, &args.tests_root))
            .collect();
        return (tests, false);
    }

    let path = manifest_path(args);
    let manifest = match manifest::Manifest::load(&path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!(
                "manifest load failed ({}): {e}; pass --walk-discovery to use the legacy directory walk",
                path.display()
            );
            std::process::exit(1);
        },
    };
    let matches = manifest.tests_under(&args.subset);
    let matched_manifest_entries = !matches.is_empty();
    let tests = matches
        .into_iter()
        .filter_map(|test| TestCase::from_manifest(test, tests_root))
        .collect();
    (tests, matched_manifest_entries)
}

fn manifest_list(args: &Args) {
    let manifest_path = manifest_path(args);
    let manifest = match manifest::Manifest::load(&manifest_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("manifest load failed ({}): {e}", manifest_path.display());
            std::process::exit(1);
        },
    };
    let tests = manifest.tests_under(&args.subset);
    let mut total = 0usize;
    let mut unhostable = 0usize;
    let mut workers = 0usize;
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for t in &tests {
        if t.is_unhostable_variant() {
            unhostable += 1;
            continue;
        }
        total += 1;
        if t.is_dedicated_worker() {
            workers += 1;
        }
        *counts.entry(t.kind.label()).or_default() += 1;
        if args.verbose {
            println!("{:<12} {}", t.kind.label(), t.url);
        }
    }
    let by_kind: Vec<String> = counts.iter().map(|(k, n)| format!("{k}={n}")).collect();
    println!(
        "manifest: {total} runnable test(s) under '{}' ({}); {workers} dedicated-worker variant(s); {unhostable} unhostable variant(s) skipped",
        if args.subset.is_empty() {
            "<all>"
        } else {
            &args.subset
        },
        by_kind.join(", "),
    );
}

fn rel(path: &Path, tests_root: &str) -> String {
    path.strip_prefix(tests_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn list(tests: &[TestCase], _args: &Args) {
    let mut counts = [0usize; 7];
    let mut manifest_backed = 0usize;
    for test in tests {
        let kind = test.kind;
        if test.from_manifest {
            manifest_backed += 1;
        }
        counts[kind as usize] += 1;
        let timeout = if test.long_timeout { " long" } else { "" };
        println!("{:<12} {}{}", kind.label(), test.name(), timeout);
    }
    println!(
        "\n{} test variant(s): {} reftest, {} print-reftest, {} testharness, {} crashtest, {} load, {} manual, {} reference{}",
        tests.len(),
        counts[Kind::Reftest as usize],
        counts[Kind::PrintReftest as usize],
        counts[Kind::Testharness as usize],
        counts[Kind::Crashtest as usize],
        counts[Kind::Load as usize],
        counts[Kind::Manual as usize],
        counts[Kind::Reference as usize],
        if manifest_backed == tests.len() {
            " (manifest-backed)"
        } else {
            ""
        },
    );
}

fn run(tests: &[TestCase], args: &Args) {
    let prev = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));

    let (mut passed, mut failed, mut skipped, mut errored) = (0, 0, 0, 0);
    for test in tests {
        let (kind, outcome) = smoke_test(test);
        match outcome {
            Outcome::Passed => {
                passed += 1;
                if args.verbose {
                    println!("PASS  {:<12} {}", kind.label(), test.name());
                }
            },
            Outcome::Failed => {
                failed += 1;
                println!("FAIL  {:<12} {}", kind.label(), test.name());
            },
            Outcome::ReadError => {
                errored += 1;
                println!("ERROR read    {}", test.name());
            },
            Outcome::Skipped => {
                skipped += 1;
                if args.verbose {
                    println!("SKIP  {:<12} {}", kind.label(), test.name());
                }
            },
        }
    }

    panic::set_hook(prev);

    println!(
        "\ncrash-smoke: {} passed, {} failed, {} errored, {} skipped (of {} files)",
        passed,
        failed,
        errored,
        skipped,
        tests.len()
    );
    if failed > 0 || errored > 0 {
        std::process::exit(1);
    }
}

#[cfg(feature = "netfetch")]
fn setup_server(args: &Args) -> Option<net::ServerCtx> {
    if !args.spawn_server && args.server_base.is_none() {
        return None;
    }
    let ca = Path::new(&args.tests_root).join("tools/certs/cacert.pem");
    if let Err(e) = net::trust_wpt_ca(&ca) {
        eprintln!("server mode setup failed: {e}");
        std::process::exit(2);
    }
    let result = if args.spawn_server {
        eprintln!("spawning `wpt serve` under {} ...", args.tests_root);
        net::ServerCtx::spawn(Path::new(&args.tests_root))
    } else {
        net::ServerCtx::connect(args.server_base.clone().unwrap()).map(|s| {
            s.with_secure_origins(args.server_https_base.clone(), args.server_h2_base.clone())
        })
    };
    match result {
        Ok(s) => {
            eprintln!("server mode: driving fetch against {}", s.origin);
            net::set_page_origin(&s.origin);
            Some(s)
        },
        Err(e) => {
            eprintln!("server mode setup failed: {e}");
            std::process::exit(2);
        },
    }
}

enum TestHtml {
    Html(DecodedHtmlDocument),
    Skip(&'static str),
    ReadError,
}

enum VariantGlobal {
    Window,
    DedicatedWorker,
    Unhostable(&'static str),
}

fn variant_global(test: &TestCase) -> VariantGlobal {
    let name = test.name();
    if name.contains(".sharedworker") {
        return VariantGlobal::Unhostable("sharedworker-unsupported");
    }
    if name.contains(".serviceworker") {
        return VariantGlobal::Unhostable("serviceworker-unsupported");
    }
    if name.contains(".shadowrealm-") {
        return VariantGlobal::Unhostable("shadowrealm-unsupported");
    }
    let file = test
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if file.ends_with(".worker.js")
        || name.contains(".worker.")
        || name.contains(".worker?")
        || name.contains(".worker-module.")
    {
        return VariantGlobal::DedicatedWorker;
    }
    if file.ends_with(".any.js") {
        let src = fs::read_to_string(&test.path).unwrap_or_default();
        let (_, globals) = harness::meta_directives(&src);
        let Some(globals) = globals else {
            return VariantGlobal::Window;
        };
        let tokens: Vec<&str> = globals.split(',').map(str::trim).collect();
        let window_ok = tokens
            .iter()
            .any(|t| *t == "default" || t.starts_with("window"));
        if !window_ok {
            let worker_ok = tokens
                .iter()
                .any(|t| matches!(*t, "worker" | "dedicatedworker" | "default"));
            return if worker_ok {
                VariantGlobal::DedicatedWorker
            } else {
                VariantGlobal::Unhostable("non-window-global")
            };
        }
    }
    VariantGlobal::Window
}

fn synthesize_worker_wrapper(test: &TestCase) -> Option<String> {
    let name = test.path.file_name()?.to_str()?;
    let (global, options) = if test.name().contains(".worker-module.") {
        ("worker-module", ", { type: \"module\" }")
    } else {
        ("worker", "")
    };
    let script = if name.ends_with(".worker.js") {
        name.to_owned()
    } else {
        format!("{}.any.{global}.js", name.strip_suffix(".any.js")?)
    };
    let query = test
        .name()
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(q))
        .filter(|q| !q.is_empty());
    let script = match query {
        Some(q) => format!("{script}?{q}"),
        None => script,
    };
    let timeout_meta = if test.long_timeout {
        "<meta name=\"timeout\" content=\"long\">\n"
    } else {
        ""
    };
    Some(format!(
        "<!doctype html><meta charset=utf-8>\n{timeout_meta}\
         <script src=\"/resources/testharness.js\"></script>\n\
         <script src=\"/resources/testharnessreport.js\"></script>\n\
         <div id=log></div>\n\
         <script>fetch_tests_from_worker(new Worker(\"{script}\"{options}));</script>\n"
    ))
}

fn load_test_document_disk(test: &TestCase) -> TestHtml {
    if is_any_js(&test.path) {
        let synthesized = match variant_global(test) {
            VariantGlobal::Unhostable(reason) => return TestHtml::Skip(reason),
            VariantGlobal::DedicatedWorker => {
                synthesize_worker_wrapper(test).ok_or("dedicated-worker-unsupported")
            },
            VariantGlobal::Window => {
                synthesize_any_js(&test.path, Some(test.name()), test.long_timeout)
                    .ok_or("non-window-global")
            },
        };
        return match synthesized {
            Ok(html) => TestHtml::Html(DecodedHtmlDocument::from_text(html, None)),
            Err(reason) => TestHtml::Skip(reason),
        };
    }
    let Ok(bytes) = fs::read(&test.path) else {
        return TestHtml::ReadError;
    };
    TestHtml::Html(decode_html_document(
        &bytes,
        Some(disk_content_type(&test.path)),
        Default::default(),
    ))
}

fn build_test_html_disk(test: &TestCase) -> TestHtml {
    if test.kind != Kind::Testharness {
        return TestHtml::Skip("non-testharness");
    }
    load_test_document_disk(test)
}

fn dump(tests: &[TestCase], args: &Args) {
    let renderer = match render::Renderer::boot() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("cannot boot renderer (needs a GPU): {e}");
            std::process::exit(1);
        },
    };
    let viewport = render::RenderViewport::new(REFTEST_W, REFTEST_H, args.device_scale)
        .expect("parse_args validates --device-scale");
    let tests_root = Path::new(&args.tests_root);
    let out_dir = Path::new(".cargo-check-logs/dump");
    let _ = fs::create_dir_all(out_dir);
    for test in tests {
        let Ok(bytes) = fs::read(&test.path) else {
            continue;
        };
        let test_html = String::from_utf8_lossy(&bytes).into_owned();
        if test.kind != Kind::Reftest {
            continue;
        }
        let refs = &test.refs;
        if refs.is_empty() {
            continue;
        }
        let test_dir = test.path.parent().unwrap_or(tests_root);
        let render = |html: &str, dir: &Path, xml: bool| {
            renderer
                .render_html(html, dir, tests_root, viewport, xml)
                .map(|rendered| rendered.image)
        };
        let t = match render(&test_html, test_dir, is_xml_path(&test.path)) {
            Ok(image) => image,
            Err(error) => {
                eprintln!("cannot dump {}: {error}", test.name());
                continue;
            },
        };
        let stem = test
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("dump");
        let scale_suffix = if viewport.device_scale() == 1.0 {
            String::new()
        } else {
            format!("@{}x", viewport.device_scale())
        };
        let tp = out_dir.join(format!("{stem}{scale_suffix}.test.png"));
        let _ = t.save(&tp);
        for (i, edge) in refs.iter().enumerate() {
            let Ok(Some((ref_path, ref_html))) =
                resolve_reftest_reference(&test.path, &edge.url, tests_root)
            else {
                eprintln!("cannot dump {} reference {}", test.name(), edge.url);
                continue;
            };
            let ref_dir = ref_path.parent().unwrap_or(tests_root);
            let r = match render(&ref_html, ref_dir, is_xml_path(&ref_path)) {
                Ok(image) => image,
                Err(error) => {
                    eprintln!("cannot dump {} reference: {error}", test.name());
                    continue;
                },
            };
            let suffix = if i == 0 {
                String::new()
            } else {
                format!("-{}", i + 1)
            };
            let rp = out_dir.join(format!("{stem}{scale_suffix}.ref{suffix}.png"));
            let _ = r.save(&rp);
            let s = diff_stats(&t, &r);
            let pct = (s.differing * 100).checked_div(s.total).unwrap_or(0);
            println!(
                "DUMP {} {:?} {} -> {} / {}  (diff={pct}% maxδ={})",
                test.name(),
                edge.relation,
                edge.url,
                tp.display(),
                rp.display(),
                s.max_channel_diff
            );
        }
    }
}
