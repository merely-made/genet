// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The legacy `clip` value family.

use livery::values::{Clip, ClipEdge, Length};

#[test]
fn clip_parses_auto_and_both_rect_separators() {
    assert_eq!("auto".parse::<Clip>().unwrap(), Clip::Auto);
    let zero = ClipEdge::Length(Length::px(0.0));
    let hidden = Clip::Rect {
        top: zero,
        right: zero,
        bottom: zero,
        left: zero,
    };
    assert_eq!("rect(0, 0, 0, 0)".parse::<Clip>().unwrap(), hidden);
    assert_eq!("RECT(0px 0px 0px 0px)".parse::<Clip>().unwrap(), hidden);
    assert_eq!(hidden.to_string(), "rect(0px, 0px, 0px, 0px)");

    let partial = "rect(auto, 10px, 20px, auto)".parse::<Clip>().unwrap();
    assert_eq!(partial.to_string(), "rect(auto, 10px, 20px, auto)");
    assert_eq!(partial.to_string().parse::<Clip>().unwrap(), partial);
}

#[test]
fn clip_rejects_percentages_and_wrong_edge_counts() {
    for invalid in [
        "rect(0, 0, 0)",
        "rect(0, 0, 0, 0, 0)",
        "rect(10%, 0, 0, 0)",
        "rect(0, 0, 0, 0",
        "inset(0)",
        "none",
    ] {
        assert!(invalid.parse::<Clip>().is_err(), "{invalid} parsed");
    }
}

#[test]
fn clip_rect_measures_from_the_top_left_border_corner() {
    assert_eq!(Clip::Auto.rect_px(100.0, 50.0), None);
    let clip = "rect(5px, 30px, 15px, 10px)".parse::<Clip>().unwrap();
    assert_eq!(clip.rect_px(100.0, 50.0), Some((10.0, 5.0, 30.0, 15.0)));
    // `auto` is the box's own edge.
    let clip = "rect(auto, auto, auto, auto)".parse::<Clip>().unwrap();
    assert_eq!(clip.rect_px(100.0, 50.0), Some((0.0, 0.0, 100.0, 50.0)));
    // An inverted rectangle is empty, never negative.
    let clip = "rect(20px, 10px, 5px, 40px)".parse::<Clip>().unwrap();
    assert_eq!(clip.rect_px(100.0, 50.0), Some((40.0, 20.0, 40.0, 20.0)));
}
