// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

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

/// Extra https trust is opt-in and names one PEM file.
#[test]
fn extra_https_trust_is_opt_in() {
    assert_eq!(run(&["--url", "a.html"]).trust_ca, None);
    let config = run(&["--url", "a.html", "--trust-ca", "/certs/cacert.pem"]);
    assert_eq!(config.trust_ca, Some(PathBuf::from("/certs/cacert.pem")));
    assert!(parse(args(&["--url", "a.html", "--trust-ca"])).is_err());
    assert!(USAGE.contains("--trust-ca"));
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
