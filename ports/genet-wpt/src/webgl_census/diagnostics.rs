// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Diagnostic replays only. Sample the last completed work even when the
//! runtime cannot yield. The sampler never owns a handle to the score journal.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use script_engine_api::{CallCx, NativeFn, ScriptEngine};
use script_runtime_api::{
    Runtime, WebGlFactory, WebGlHandler,
    webgl_api::{Command, Reply},
};
use serde::Serialize;
use serde_json::json;

// Includes any partial line at process death. Cap each page independently.
const MAX_BYTES: usize = 256 * 1024;
const PERIOD: Duration = Duration::from_secs(1);

#[derive(Clone, Default, Serialize)]
struct Schedule {
    turn: u64,
    timer: bool,
    network: usize,
    workers: bool,
    frame: bool,
}

#[derive(Clone, Default, Serialize)]
struct Progress {
    last_completed: &'static str,
    scheduled: Option<Schedule>,
    khronos_assertions: u64,
    /// Bounded example from the active dEQP loop, never a scoring input.
    sampled_assertion: Option<String>,
    dispatches: u64,
    dispatch_us: u64,
    readback_us: u64,
    draw_us: u64,
    sync_us: u64,
    longest_us: u64,
    longest_command: Option<&'static str>,
    last_command: Option<&'static str>,
    in_flight: Option<&'static str>,
    #[serde(skip)]
    entered: Option<Instant>,
}

type Shared = Arc<Mutex<Progress>>;
thread_local! {
    static CURRENT: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

pub(super) struct Run {
    path: PathBuf,
    engine: String,
    attempt: usize,
}

impl Run {
    pub(super) fn from_env(path: &Path) -> Option<Self> {
        let attempt = std::env::var("GENET_WEBGL_DIAGNOSTIC_ATTEMPT").ok()?;
        Some(Self {
            path: path.to_owned(),
            engine: std::env::var("GENET_WEBGL_CENSUS_ENGINE").expect("census engine"),
            attempt: attempt.parse().ok()?,
        })
    }

    pub(super) fn begin(&self, index: usize, profile: &str, rel: &str) -> Option<Page> {
        match self.try_begin(index, profile, rel) {
            Ok(page) => Some(page),
            Err(error) => {
                eprintln!("WebGL diagnostic sampling unavailable for {rel}: {error}");
                None
            },
        }
    }

    fn try_begin(&self, index: usize, profile: &str, rel: &str) -> io::Result<Page> {
        let file = self
            .path
            .with_extension(format!("progress-{}-{index}.ndjson", self.attempt));
        let mut out = File::create_new(file)?;
        let start = Instant::now();
        let progress = Arc::new(Mutex::new(Progress {
            last_completed: "start",
            ..Default::default()
        }));
        let sampled = progress.clone();
        let (stop, done) = mpsc::channel();
        let identity = json!({
            "engine": self.engine, "profile": profile, "path": rel,
            "attempt": self.attempt, "pid": std::process::id(),
        });
        let writer = thread::Builder::new().spawn(move || {
            let mut remaining = MAX_BYTES;
            let mut terminal = false;
            loop {
                let snapshot = sampled.lock().unwrap().clone();
                let mut entry = identity.clone();
                entry["elapsed_ms"] = json!(start.elapsed().as_millis());
                entry["in_flight_ms"] = json!(snapshot.entered.map(|t| t.elapsed().as_millis()));
                entry["progress"] = json!(snapshot);
                entry["terminal"] = json!(terminal);
                if let Err(error) = append(&mut out, &mut remaining, &entry) {
                    eprintln!("WebGL diagnostic sampling stopped: {error}");
                    return;
                }
                if terminal {
                    break;
                }
                terminal = !matches!(
                    done.recv_timeout(PERIOD),
                    Err(mpsc::RecvTimeoutError::Timeout)
                );
            }
        })?;
        CURRENT.with_borrow_mut(|page| *page = Some(progress));
        Ok(Page {
            stop,
            writer: Some(writer),
        })
    }
}

fn append(
    out: &mut impl Write,
    remaining: &mut usize,
    entry: &serde_json::Value,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(entry)?;
    line.push(b'\n');
    *remaining = remaining
        .checked_sub(line.len())
        .ok_or_else(|| io::Error::other("size limit"))?;
    out.write_all(&line)
}

pub(super) struct Page {
    stop: mpsc::Sender<()>,
    writer: Option<thread::JoinHandle<()>>,
}

impl Drop for Page {
    fn drop(&mut self) {
        CURRENT.with_borrow_mut(|slot| *slot = None);
        let _ = self.stop.send(());
        if let Some(writer) = self.writer.take()
            && writer.join().is_err()
        {
            eprintln!("WebGL diagnostic sampler failed");
        }
    }
}

pub(super) fn loaded() {
    CURRENT.with_borrow(|page| {
        if let Some(page) = page {
            page.lock().unwrap().last_completed = "document-loaded";
        }
    });
}

pub(crate) fn turn(turn: u64, timer: bool, network: usize, workers: bool, frame: bool) {
    CURRENT.with_borrow(|page| {
        if let Some(page) = page {
            let mut p = page.lock().unwrap();
            p.scheduled = Some(Schedule {
                turn,
                timer,
                network,
                workers,
                frame,
            });
            p.last_completed = "drive-turn";
        }
    });
}

// Count inside the callback rather than evaluating JS from another thread or
// polling the final reporter on each turn. A synchronous loop may never yield.
struct Assertion;

impl<E: ScriptEngine> NativeFn<E> for Assertion {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some(page) = CURRENT.with_borrow(Clone::clone) {
            let sample = {
                let mut p = page.lock().unwrap();
                p.khronos_assertions += 1;
                p.last_completed = "assertion";
                p.khronos_assertions % 1024 == 1
            };
            if sample {
                // Never hold the sampler lock across a VM call.
                let value = cx.arg(0);
                let name = cx.value_to_string(&value)?;
                page.lock().unwrap().sampled_assertion = Some(name.chars().take(160).collect());
            }
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn observe<E: ScriptEngine>(rt: &mut Runtime<E>) -> Result<(), String> {
    let Some(page) = CURRENT.with_borrow(Clone::clone) else {
        return Ok(());
    };
    let realm = rt.top_realm();
    rt.engine_mut()
        .set_function_in_realm::<Assertion>(realm, "__genetObserveCheck", 1)
        .map_err(|error| format!("install diagnostic counter: {error:?}"))?;
    rt.eval(r#"
        ((reporter, path, observe) => {
            delete globalThis.__genetObserveCheck;
            const report = reporter.reportResults;
            reporter.reportResults = (pagePath, success, message, skipped) => {
                report(pagePath, success, message, skipped);
                // Only pass small primitive strings. Coercing an object twice
                // could run author code that changes the test's behaviour.
                if (pagePath === path && !skipped)
                    observe(typeof message === 'string' && message.length <= 512 ? message : '');
            };
        })(window.parent.webglTestHarness, window.location.pathname, globalThis.__genetObserveCheck);
    "#).map_err(|error| format!("observe diagnostic checks: {error:?}"))?;
    page.lock().unwrap().last_completed = "reporter-installed";
    Ok(())
}

// Time the production handler itself. In particular, do not invent a GL
// result, synchronize the device, or log GL payloads. A long call is a
// dispatch boundary, not proof of GPU wait without external samples.
pub(super) fn timed(mut factory: WebGlFactory) -> WebGlFactory {
    let Some(page) = CURRENT.with_borrow(Clone::clone) else {
        return factory;
    };
    Box::new(move |request| {
        let inner = factory(request)?;
        Some(Box::new(Timed {
            inner,
            page: page.clone(),
        }))
    })
}

struct Timed {
    inner: Box<dyn WebGlHandler>,
    page: Shared,
}

impl WebGlHandler for Timed {
    fn dispatch(&mut self, command: Command) -> Reply {
        let kind = match &command {
            Command::ReadPixels { .. } => "readPixels",
            Command::GetBufferSubData { .. } => "getBufferSubData",
            Command::SnapshotCanvas => "snapshot",
            Command::CopyBufferSubData { .. } => "copyBufferSubData",
            Command::Finish => "finish",
            Command::Flush => "flush",
            Command::ClientWaitSync { .. }
            | Command::WaitSync { .. }
            | Command::PublishCompletions => "sync",
            Command::DrawArrays { .. } | Command::DrawArraysInstanced { .. } => "drawArrays",
            Command::DrawElements { .. } | Command::DrawElementsInstanced { .. } => "drawElements",
            Command::LinkProgram(_) => "linkProgram",
            Command::CompileShader(_) => "compileShader",
            _ => "other",
        };
        let start = Instant::now();
        {
            let mut p = self.page.lock().unwrap();
            p.in_flight = Some(kind);
            p.entered = Some(start);
        }
        let reply = self.inner.dispatch(command);
        let elapsed = start.elapsed().as_micros() as u64;
        let mut p = self.page.lock().unwrap();
        p.dispatches += 1;
        p.dispatch_us += elapsed;
        p.last_completed = "dispatch";
        p.last_command = Some(kind);
        p.in_flight = None;
        p.entered = None;
        match kind {
            "readPixels" | "getBufferSubData" | "snapshot" => p.readback_us += elapsed,
            "drawArrays" | "drawElements" => p.draw_us += elapsed,
            "finish" | "flush" | "sync" => p.sync_us += elapsed,
            _ => {},
        }
        if elapsed > p.longest_us {
            p.longest_us = elapsed;
            p.longest_command = Some(kind);
        }
        reply
    }
}

#[test]
fn unavailable_sidecar_does_not_activate_sampling_or_abort_the_page() {
    let run = Run {
        path: std::env::current_exe()
            .unwrap()
            .join("not-a-directory.jsonl"),
        engine: "bole".to_owned(),
        attempt: 1,
    };
    assert!(run.begin(0, "2", "control").is_none());
    assert!(CURRENT.with_borrow(Option::is_none));
}

#[test]
fn synchronous_checks_are_visible_without_changing_late_failures() {
    use super::{Engine, tests::control};

    for engine in [Engine::Boa, Engine::Nova] {
        let progress = Shared::default();
        CURRENT.with_borrow_mut(|slot| *slot = Some(progress.clone()));
        let result = control(
            engine,
            r#"
            for (let i = 0; i < 2048; i++) window.reportTestResultsToHarness(true, 'ok');
            window.reportTestResultsToHarness(false, 'late');
            window.notifyFinishedToHarness();
        "#,
            true,
        );
        CURRENT.with_borrow_mut(|slot| *slot = None);
        assert_eq!(result["khronos"]["pass"], 2048, "{result:#}");
        assert_eq!(result["khronos"]["fail"], 1, "{result:#}");
        assert_eq!(progress.lock().unwrap().khronos_assertions, 2049);
        assert_eq!(progress.lock().unwrap().sampled_assertion.as_deref(), Some("late"));
    }
}

#[test]
fn sidecar_reserves_whole_records_before_writing() {
    let mut bytes = Vec::new();
    let mut remaining = 4;
    append(&mut bytes, &mut remaining, &json!({})).unwrap();
    assert!(append(&mut bytes, &mut remaining, &json!({})).is_err());
    assert_eq!(bytes, b"{}\n");
    assert_eq!(remaining, 1);
}
