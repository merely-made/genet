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
  --rtc-bind <IP>     Concrete local RTC address (default 127.0.0.1; host candidates only).
  --retain-nested-paint Try retained paint for one nested scrollport.
  --retain-root-paint  Try retained root-scroll paint in native Livery.
  --size <WxH>         Window size in physical pixels (default 960x640).
  --frames <N>         Present N frames, then exit once any receipt condition matches.
  --artifact <path>    Write the captured frame as a PNG and print its digest.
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
                       with <op> one of style, class or child.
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
    pub size: (u32, u32),
    pub retain_root_paint: bool,
    pub retain_nested_paint: bool,
    pub frames: Option<u32>,
    pub artifact: Option<PathBuf>,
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
    let mut size = DEFAULT_SIZE;
    let mut retain_root_paint = false;
    let mut retain_nested_paint = false;
    let mut frames = None;
    let mut artifact = None;
    let mut a11y_dump = None;
    let mut expect_heading = None;
    let mut receipt_timeout = std::time::Duration::from_millis(DEFAULT_RECEIPT_TIMEOUT_MS);
    let mut actions = Vec::new();
    let mut mutations = Vec::new();
    let mut timing_json = None;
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
        size,
        retain_root_paint,
        retain_nested_paint,
        frames,
        artifact,
        a11y_dump,
        expect_heading,
        receipt_timeout,
        actions,
        mutations,
        timing_json,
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
mod tests {
    use super::*;

    fn args(raw: &[&str]) -> Vec<String> {
        raw.iter().map(|text| (*text).to_owned()).collect()
    }

    fn run(raw: &[&str]) -> Config {
        match parse(args(raw)).expect("parses") {
            Invocation::Run(config) => *config,
            Invocation::Help => panic!("expected a run, got help"),
        }
    }

    #[test]
    fn a_bare_url_takes_the_default_window() {
        let config = run(&["--url", "https://example.invalid/a"]);
        assert_eq!(config.address, "https://example.invalid/a");
        assert_eq!(config.engine, EngineChoice::Livery);
        assert_eq!(config.size, DEFAULT_SIZE);
        assert_eq!(config.frames, None);
        assert_eq!(config.artifact, None);
        assert_eq!(
            config.receipt_timeout,
            std::time::Duration::from_millis(DEFAULT_RECEIPT_TIMEOUT_MS)
        );
        assert!(config.actions.is_empty());
    }

    #[test]
    fn a_receipt_run_carries_its_frames_size_and_artifact() {
        let config = run(&[
            "--url",
            "file:///x/a.html",
            "--size",
            "400x300",
            "--frames",
            "3",
            "--artifact",
            "out.png",
            "--expect-heading",
            "Finished receipt",
        ]);
        assert_eq!(config.size, (400, 300));
        assert_eq!(config.frames, Some(3));
        assert_eq!(config.artifact, Some(PathBuf::from("out.png")));
        assert_eq!(config.expect_heading.as_deref(), Some("Finished receipt"));
        assert_eq!(config.a11y_dump, None, "the dump is opt-in");
    }

    /// The accessibility dump is an independent receipt seam: it neither
    /// requires nor implies `--artifact`, and it is absent unless asked for.
    #[test]
    fn the_accessibility_dump_is_its_own_opt_in_receipt_seam() {
        let config = run(&[
            "--url",
            "file:///x/a.html",
            "--frames",
            "2",
            "--a11y-dump",
            "tree.txt",
        ]);
        assert_eq!(config.a11y_dump, Some(PathBuf::from("tree.txt")));
        assert_eq!(config.artifact, None);
        assert!(
            parse(args(&["--url", "a.html", "--a11y-dump"])).is_err(),
            "the flag needs its value"
        );
    }

    #[test]
    fn engine_selection_is_explicit_and_closed() {
        for (selector, choice, name) in [
            ("bole", EngineChoice::Boa, "bole"),
            ("VANO", EngineChoice::Nova, "vano"),
            ("boa", EngineChoice::Boa, "bole"),
            ("nova", EngineChoice::Nova, "vano"),
        ] {
            let engine = run(&["--url", "a.html", "--engine", selector]).engine;
            assert_eq!(engine, choice);
            assert_eq!(engine.name(), name);
        }
        assert!(parse(args(&["--url", "a.html", "--engine", "other"])).is_err());
    }

    #[test]
    fn actions_parse_in_order_and_reject_nonsense() {
        let config = run(&[
            "--url",
            "file:///x/a.html",
            "--actions",
            "scroll:0,200; click:40.5,120",
        ]);
        assert_eq!(
            config.actions,
            vec![
                Action::Scroll { dx: 0.0, dy: 200.0 },
                Action::Click { x: 40.5, y: 120.0 },
            ]
        );
        assert!(parse_action("scroll:0").is_err(), "one operand is not two");
        assert!(parse_action("jump:1,2").is_err(), "unknown action name");
        assert!(parse_action("scroll:a,2").is_err(), "operands are numbers");
    }

    /// The mutation instrument is opt-in on both halves: a run mutates only
    /// when asked, and writes a timing receipt only when given a path.
    #[test]
    fn the_mutation_instrument_is_opt_in_on_both_halves() {
        let plain = run(&["--url", "a.html"]);
        assert!(plain.mutations.is_empty());
        assert_eq!(plain.timing_json, None);
        assert_eq!(plain.warmup_frames, DEFAULT_WARMUP_FRAMES);

        let config = run(&[
            "--url",
            "a.html",
            "--frames",
            "60",
            "--mutate",
            "ctl:style:4; view:style",
            "--timing-json",
            "bench.json",
            "--warmup-frames",
            "2",
        ]);
        assert_eq!(config.mutations.len(), 2);
        assert_eq!(config.mutations[0].prefix, "ctl");
        assert_eq!(config.mutations[0].per_frame, 4);
        assert_eq!(config.timing_json, Some(PathBuf::from("bench.json")));
        assert_eq!(config.warmup_frames, 2);

        assert!(parse(args(&["--url", "a.html", "--mutate"])).is_err());
        assert!(parse(args(&["--url", "a.html", "--mutate", "ctl:spin"])).is_err());
        assert!(parse(args(&["--url", "a.html", "--warmup-frames", "many"])).is_err());
    }

    /// The engine phase instrument is opt-in too, and takes no operand: a run
    /// that does not ask for it pays nothing and reports nothing.
    #[test]
    fn the_phase_instrument_is_opt_in_and_operandless() {
        assert!(!run(&["--url", "a.html"]).phase_timing);
        assert!(run(&["--url", "a.html", "--phase-timing"]).phase_timing);
        let config = run(&[
            "--url",
            "a.html",
            "--frames",
            "1",
            "--phase-timing",
            "--timing-json",
            "first-frame.json",
        ]);
        assert!(config.phase_timing);
        assert_eq!(config.timing_json, Some(PathBuf::from("first-frame.json")));
        assert!(USAGE.contains("--phase-timing"));
    }

    #[test]
    fn the_argument_surface_stays_closed() {
        assert_eq!(parse(args(&["--help"])).expect("help"), Invocation::Help);
        assert!(parse(args(&[])).is_err(), "--url is required");
        assert!(
            parse(args(&["--url", "a.html", "--profile", "reader"])).is_err(),
            "ortet has no profiles; an unknown flag must not be ignored"
        );
        assert!(parse(args(&["--url"])).is_err(), "a flag needs its value");
        assert!(
            parse(args(&["--url", "a.html", "--frames", "0"])).is_err(),
            "a zero-frame run would present nothing"
        );
        assert!(parse(args(&["--url", "a.html", "--size", "0x10"])).is_err());
        assert!(parse(args(&["--url", "a.html", "--size", "wide"])).is_err());
        assert!(parse(args(&["--url", "a.html", "--expect-heading", "done"])).is_err());
        let completion = run(&[
            "--url",
            "a.html",
            "--artifact",
            "out.png",
            "--expect-heading",
            "done",
            "--timeout-ms",
            "250",
        ]);
        assert_eq!(completion.frames, None);
        assert_eq!(
            completion.receipt_timeout,
            std::time::Duration::from_millis(250)
        );
        assert!(parse(args(&["--url", "a.html", "--timeout-ms", "0"])).is_err());
    }

    /// A Windows drive letter is one character, so it must not read as a URL
    /// scheme; that is the whole reason the scheme test has a length floor.
    #[test]
    fn a_drive_letter_is_not_a_url_scheme() {
        assert_eq!(url_scheme("https://example.invalid/"), Some("https"));
        assert_eq!(url_scheme("file:///x/a.html"), Some("file"));
        assert_eq!(url_scheme("data:text/html,<p>x</p>"), Some("data"));
        assert_eq!(url_scheme("C:\\pages\\a.html"), None);
        assert_eq!(url_scheme("a.html"), None);
        assert_eq!(url_scheme("#deep"), None);
        assert_eq!(
            url_scheme("2fast://x"),
            None,
            "a scheme starts with a letter"
        );
    }

    #[test]
    fn filesystem_addresses_become_absolute_file_urls() {
        assert_eq!(
            file_url_from_path(Path::new("/x/a.html")),
            "file:///x/a.html"
        );
        assert_eq!(
            file_url_from_path(Path::new("C:\\pages\\a.html")),
            "file:///C:/pages/a.html"
        );
        // A URL argument is left exactly as typed.
        assert_eq!(
            address_from_argument("file:///x/a.html").expect("passes through"),
            "file:///x/a.html"
        );
        let relative = address_from_argument("a.html").expect("resolves");
        assert!(
            relative.starts_with("file://") && relative.ends_with("/a.html"),
            "a relative path becomes an absolute file URL, got {relative}"
        );
    }
}
