// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Ortet's command line.
//!
//! A deliberately small command surface: an address, an engine, a window size,
//! a frame budget, a bounded receipt, and a small action list that lets a run
//! drive the document the way a person's hands would. Anything larger than this
//! is a product decision, and product decisions are Mere's.

use std::path::{Path, PathBuf};

use crate::mutate::MutationSpec;

/// The window ortet opens when `--size` is absent.
pub const DEFAULT_SIZE: (u32, u32) = (960, 640);
pub const DEFAULT_RECEIPT_TIMEOUT_MS: u64 = 10_000;
/// Frames the timing summary skips by default: the cold first frame.
pub const DEFAULT_WARMUP_FRAMES: u32 = 1;

pub const USAGE: &str = "\
ortet — the raw Genet host: one window, one document, no chrome.

usage: ortet --url <address> [options]

  --url <address>      A file path, a file:// URL, or an http(s) URL.
  --webdriver <port>   Serve WebDriver on IPv4 loopback with the selected script engine.
  --engine <name>      Session engine: livery (default), bole, or vano.
  --trust-ca <pem>     Also trust the certificates in this PEM file for https,
                       e.g. a test server's own CA (WPT's tools/certs/cacert.pem).
  --rtc-bind <IP>     Concrete local RTC address (default 127.0.0.1; host candidates only).
  --canvas-gpu        Draw 2D canvases on the GPU (default: the CPU).
  --retain-nested-paint Try retained paint for one nested scrollport.
  --retain-root-paint  Try retained root-scroll paint in native Livery.
  --size <WxH>         Window size in physical pixels (default 960x640).
  --frames <N>         Present N frames, then exit once any receipt condition matches.
  --artifact <path>    Write the captured frame as a PNG and print its digest.
  --authoring-guide <x>,<y>
                      Draw the box model and text caret at a viewport point.
  --a11y-dump <path>   Append every accessibility projection this run publishes
                       to a text file, one block per revision. A receipt reads
                       the role, name, actions and viewport bounds of the nodes
                       it cares about without driving a platform client.
  --expect-heading <text>
                      Require the captured session's semantic heading report
                      to contain this exact text. Without --frames, --artifact
                      is required and the host sleeps until work wakes it.
  --timeout-ms <N>     Receipt completion deadline (default 10000ms).
  --actions <list>     Drive the document once, after its first laid-out frame.
                       Steps are separated by ';' or ',' and are one of:
                         scroll:<dx>,<dy>   scroll at the viewport centre
                         click:<x>,<y>      press and release at a point
                       e.g. --actions 'scroll:0,200' or 'click:40,120'
  --mutate <list>      Apply a deterministic host-driven DOM mutation every
                       frame, with no script engine in the session. Streams are
                       separated by ';' and shaped <id-prefix>:<op>[:<per-frame>],
                       with <op> one of style, class, text or child.
                       e.g. --mutate 'ctl:style:4; view:style; ctl:child'
  --timing-json <path> Write the per-frame phase receipt: actual work
                       (mutate, frame, raster, compose) and presentation wait
                       (acquire, present) for every frame, with medians and p95.
  --warmup-frames <N>  Frames excluded from the timing summary (default 1). The
                       first frame of a Genet document is a parse/style/layout
                       cold start, which is lane T2's measurement, not this one's.
  --phase-timing       Turn on the engine's parse/style/layout/paint spans and
                       report them per frame, so a first frame is attributed
                       without generating a fixture per factor. Printed on exit
                       and written into --timing-json when both are given.
  --help               Print this and exit.
";

/// One driving step for a bounded run. Ortet has no scripting language and
/// wants none: these are the two gestures a receipt needs to show that scroll
/// and link activation reach the session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Scroll { dx: f32, dy: f32 },
    Click { x: f32, y: f32 },
}

/// The concrete session engine selected for a native run.
///
/// This is host policy. The selected engine still enters the shell through the
/// shared `SessionEngine<Scene>` contract, and the shell reports the engine's
/// own id in its outcome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EngineChoice {
    #[default]
    Livery,
    Boa,
    Nova,
}

impl EngineChoice {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Livery => "livery",
            Self::Boa => "bole",
            Self::Nova => "vano",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The address as the session engine will see it: an absolute `file://`
    /// URL for anything that named the filesystem, otherwise as given.
    pub address: String,
    pub engine: EngineChoice,
    pub webdriver: Option<u16>,
    pub rtc_bind: std::net::IpAddr,
    /// Element canvases draw on the GPU (R1: the CPU is the default).
    pub canvas_gpu: bool,
    pub size: (u32, u32),
    pub retain_root_paint: bool,
    pub retain_nested_paint: bool,
    pub frames: Option<u32>,
    pub artifact: Option<PathBuf>,
    pub authoring_guide: Option<[f32; 2]>,
    /// Where to append the accessibility projections this run publishes. This
    /// is a receipt seam beside `--artifact`, not a live API: it lets a headed
    /// receipt read the projection the host actually advertised at the frame
    /// it captured, instead of inferring semantics from pixels.
    pub a11y_dump: Option<PathBuf>,
    /// A bounded receipt completion condition over the engine-owned semantic
    /// session report. This keeps scripted acceptance out of screenshot-only
    /// territory without adding a page-automation language to Ortet.
    pub expect_heading: Option<String>,
    /// Bound for completion-driven receipt conditions.
    pub receipt_timeout: std::time::Duration,
    pub actions: Vec<Action>,
    /// The host mutation streams driven once per presented frame. Empty means
    /// the run measures an unmutated document, which is still a useful
    /// baseline for the same fixture.
    pub mutations: Vec<MutationSpec>,
    /// Where to write the per-frame phase receipt.
    pub timing_json: Option<PathBuf>,
    /// Extra https roots, read from a PEM file, for a test server's own CA.
    pub trust_ca: Option<PathBuf>,
    /// Frames excluded from the timing summary.
    pub warmup_frames: u32,
    /// Whether to turn on the engine's phase spans for this run.
    pub phase_timing: bool,
}

/// What `parse` produced: a run, or a request for the usage text.
#[derive(Clone, Debug, PartialEq)]
pub enum Invocation {
    Run(Box<Config>),
    Help,
}

/// Parse ortet's arguments, excluding `argv[0]`.
pub fn parse<I>(arguments: I) -> Result<Invocation, String>
where
    I: IntoIterator<Item = String>,
{
    let mut url = None;
    let mut engine = EngineChoice::default();
    let mut webdriver = None;
    let mut rtc_bind: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let mut canvas_gpu = false;
    let mut size = DEFAULT_SIZE;
    let mut retain_root_paint = false;
    let mut retain_nested_paint = false;
    let mut frames = None;
    let mut artifact = None;
    let mut authoring_guide = None;
    let mut a11y_dump = None;
    let mut expect_heading = None;
    let mut receipt_timeout = std::time::Duration::from_millis(DEFAULT_RECEIPT_TIMEOUT_MS);
    let mut actions = Vec::new();
    let mut mutations = Vec::new();
    let mut timing_json = None;
    let mut trust_ca = None;
    let mut phase_timing = false;
    let mut warmup_frames = DEFAULT_WARMUP_FRAMES;

    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        let mut value = |flag: &str| {
            arguments
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match argument.as_str() {
            "--help" | "-h" => return Ok(Invocation::Help),
            "--url" => url = Some(value("--url")?),
            "--webdriver" => webdriver = Some(value("--webdriver")?.parse::<u16>().map_err(|_| "--webdriver needs a TCP port")?),
            "--engine" => engine = parse_engine(&value("--engine")?)?,
            "--rtc-bind" => {
                rtc_bind = value("--rtc-bind")?.parse().map_err(|_| "--rtc-bind requires an IP address")?;
                if rtc_bind.is_unspecified() { return Err("--rtc-bind requires a concrete IP address".into()); }
            },
            "--canvas-gpu" => canvas_gpu = true,
            "--size" => size = parse_size(&value("--size")?)?,
            "--retain-root-paint" => retain_root_paint = true,
            "--retain-nested-paint" => retain_nested_paint = true,
            "--frames" => {
                let raw = value("--frames")?;
                let count: u32 = raw
                    .parse()
                    .map_err(|_| format!("--frames wants a whole number, got {raw}"))?;
                if count == 0 {
                    return Err("--frames must be at least 1".to_owned());
                }
                frames = Some(count);
            },
            "--artifact" => artifact = Some(PathBuf::from(value("--artifact")?)),
            "--authoring-guide" => authoring_guide = Some(parse_guide_point(&value("--authoring-guide")?)?),
            "--a11y-dump" => a11y_dump = Some(PathBuf::from(value("--a11y-dump")?)),
            "--expect-heading" => expect_heading = Some(value("--expect-heading")?),
            "--timeout-ms" => {
                let raw = value("--timeout-ms")?;
                let millis: u64 = raw
                    .parse()
                    .map_err(|_| format!("--timeout-ms wants a whole number, got {raw}"))?;
                if millis == 0 {
                    return Err("--timeout-ms must be at least 1".to_owned());
                }
                receipt_timeout = std::time::Duration::from_millis(millis);
            },
            "--actions" => actions = parse_actions(&value("--actions")?)?,
            "--mutate" => mutations = crate::mutate::parse_specs(&value("--mutate")?)?,
            "--timing-json" => timing_json = Some(PathBuf::from(value("--timing-json")?)),
            "--trust-ca" => trust_ca = Some(PathBuf::from(value("--trust-ca")?)),
            "--phase-timing" => phase_timing = true,
            "--warmup-frames" => {
                let raw = value("--warmup-frames")?;
                warmup_frames = raw
                    .parse()
                    .map_err(|_| format!("--warmup-frames wants a whole number, got {raw}"))?;
            },
            other => return Err(format!("unknown argument {other}")),
        }
    }

    if webdriver.is_some() && engine == EngineChoice::Livery {
        return Err("--webdriver requires --engine bole or --engine vano".into());
    }
    let url = url.or_else(|| webdriver.map(|_| "about:blank".to_owned()))
        .ok_or_else(|| "--url is required".to_owned())?;
    if expect_heading.is_some() && frames.is_none() && artifact.is_none() {
        return Err("--expect-heading without --frames needs --artifact".to_owned());
    }
    Ok(Invocation::Run(Box::new(Config {
        address: address_from_argument(&url)?,
        engine,
        webdriver,
        rtc_bind,
        canvas_gpu,
        size,
        retain_root_paint,
        retain_nested_paint,
        frames,
        artifact,
        authoring_guide,
        a11y_dump,
        expect_heading,
        receipt_timeout,
        actions,
        mutations,
        timing_json,
        trust_ca,
        warmup_frames,
        phase_timing,
    })))
}

fn parse_engine(raw: &str) -> Result<EngineChoice, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "livery" => Ok(EngineChoice::Livery),
        "bole" | "boa" => Ok(EngineChoice::Boa),
        "vano" | "nova" => Ok(EngineChoice::Nova),
        _ => Err(format!("--engine wants livery, bole, or vano, got {raw}")),
    }
}

fn parse_size(raw: &str) -> Result<(u32, u32), String> {
    let (width, height) = raw
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("--size wants WxH, got {raw}"))?;
    let width = width
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("--size width is not a number: {width}"))?;
    let height = height
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("--size height is not a number: {height}"))?;
    if width == 0 || height == 0 {
        return Err(format!("--size must be positive, got {raw}"));
    }
    Ok((width, height))
}

fn parse_actions(raw: &str) -> Result<Vec<Action>, String> {
    raw.split(';')
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .map(parse_action)
        .collect()
}

fn parse_action(step: &str) -> Result<Action, String> {
    let (name, operands) = step
        .split_once(':')
        .ok_or_else(|| format!("action {step} wants <name>:<x>,<y>"))?;
    let (first, second) = operands
        .split_once(',')
        .ok_or_else(|| format!("action {step} wants two comma-separated numbers"))?;
    let number = |text: &str| {
        text.trim()
            .parse::<f32>()
            .map_err(|_| format!("action {step} has a non-numeric operand {text}"))
    };
    let (first, second) = (number(first)?, number(second)?);
    match name.trim() {
        "scroll" => Ok(Action::Scroll {
            dx: first,
            dy: second,
        }),
        "click" => Ok(Action::Click {
            x: first,
            y: second,
        }),
        other => Err(format!("unknown action {other}")),
    }
}

fn parse_guide_point(raw: &str) -> Result<[f32; 2], String> {
    let invalid = || format!("--authoring-guide wants two finite coordinates, got {raw}");
    let (x, y) = raw.split_once(',').ok_or_else(invalid)?;
    let x: f32 = x.trim().parse().map_err(|_| invalid())?;
    let y: f32 = y.trim().parse().map_err(|_| invalid())?;
    (x.is_finite() && y.is_finite()).then_some([x, y]).ok_or_else(invalid)
}

/// Turn what the user typed into an address the fetch lanes and `resolve_href`
/// both understand.
///
/// A filesystem path becomes an absolute `file://` URL rather than staying a
/// bare path, because only the URL form makes `resolve_href` join an in-page
/// `#fragment` onto the document instead of onto its directory.
pub fn address_from_argument(raw: &str) -> Result<String, String> {
    if url_scheme(raw).is_some() {
        return Ok(raw.to_owned());
    }
    let path = Path::new(raw);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("could not read the working directory: {error}"))?
            .join(path)
    };
    Ok(file_url_from_path(&absolute))
}

/// The URL scheme of `raw`, if it has one.
///
/// A scheme is at least **two** characters, which is what keeps a Windows drive
/// path (`C:\pages\a.html`) a path rather than a `c:` URL.
pub fn url_scheme(raw: &str) -> Option<&str> {
    let index = raw.find(':')?;
    let scheme = &raw[..index];
    let alphabetic_start = scheme
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic());
    (scheme.len() >= 2
        && alphabetic_start
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then_some(scheme)
}

/// An absolute path as a `file://` URL. Backslashes become forward slashes so
/// a Windows path is a URL path; the drive letter keeps its colon, which is
/// what `LocalFetcher` reverses when it reads the file.
pub fn file_url_from_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

#[cfg(test)]
mod tests;
