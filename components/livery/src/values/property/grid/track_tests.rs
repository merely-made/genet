// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn round_trip(input: &str) -> String {
    input.parse::<GridTemplate>().expect(input).to_string()
}

#[test]
fn track_lists_serialize_in_specified_form() {
    for (input, expected) in [
        (
            "20px REPEAT(2, minmax(0, .4fr) auto) 1FR",
            "20px repeat(2, minmax(0px, 0.4fr) auto) 1fr",
        ),
        ("repeat(1, [] 10px [])", "repeat(1, 10px)"),
        ("repeat(calc(1.5), 10px)", "repeat(2, 10px)"),
        ("[] 150px [] 1fr []", "150px 1fr"),
        (
            "repeat(auto-fit, [three] minmax(max-content, 6em) [four])",
            "repeat(auto-fit, [three] minmax(max-content, 6em) [four])",
        ),
        (
            "fit-content(calc(-0.5em + 10px))",
            "fit-content(calc(-0.5em + 10px))",
        ),
        (
            "subgrid [a] repeat(auto-fill, [b] [c]) []",
            "subgrid [a] repeat(auto-fill, [b] [c]) []",
        ),
        ("subgrid", "subgrid"),
        ("calc(0.5em + 10px)", "calc(0.5em + 10px)"),
        ("calc(30% + 40vw)", "calc(30% + 40vw)"),
        (
            "minmax(calc(2em + 3px), max-content) 0px",
            "minmax(calc(2em + 3px), max-content) 0px",
        ),
    ] {
        assert_eq!(round_trip(input), expected, "{input}");
    }
}

#[test]
fn invalid_track_lists_reject() {
    for invalid in [
        "1fr minmax(.5fr, 1fr)",
        "minmax(0, -1px)",
        "minmax(0, 1fr, 1fr)",
        "repeat(0, 10px)",
        "repeat(2, )",
        "repeat(2, repeat(2, 1fr))",
        "[a] [b] 10px",
        "[auto] 10px",
        "repeat(auto-fill, 1fr)",
        "repeat(auto-fill, 10px) repeat(auto-fit, 10px)",
        "repeat(auto-fill, 10px) auto",
        "-10px",
        "[a]",
        "subgrid repeat(auto-fit, [a])",
        "subgrid repeat(auto-fill, [a]) repeat(auto-fill, [b])",
    ] {
        assert!(invalid.parse::<GridTemplate>().is_err(), "{invalid}");
    }
}

#[test]
fn explicit_counts_expand_fixed_repetitions() {
    let template: GridTemplate = "[a] 10px repeat(3, 1fr [b] auto)".parse().unwrap();
    assert_eq!(template.explicit_track_count(), Some(7));
    let auto: GridTemplate = "repeat(auto-fill, 10px)".parse().unwrap();
    assert_eq!(auto.explicit_track_count(), None);
}

#[test]
fn negative_math_breadths_clamp_to_zero_at_computed_time() {
    let resolve = |input: &str| {
        GridAutoTracks::from_str(input)
            .unwrap()
            .resolve_font_relative(40.0, 16.0)
            .to_string()
    };
    assert_eq!(resolve("calc(10px - 0.5em)"), "0px");
    assert_eq!(
        resolve("minmax(calc(10px - 0.5em), max-content)"),
        "minmax(0px, max-content)"
    );
    assert_eq!(
        resolve("fit-content(calc(10px + 0.5em))"),
        "fit-content(30px)"
    );
    assert_eq!(
        resolve("fit-content(calc(10px - 0.5em))"),
        "fit-content(0px)"
    );
}
