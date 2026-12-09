// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use livery::media::ViewportSizes;
use livery::values::{LengthPercentage, RelativeLengthEnvironment};

fn parse(input: &str) -> LengthPercentage {
    input.parse().expect(input)
}

#[test]
fn ex_round_trips_alone_and_in_calc() {
    assert_eq!(parse("2ex").to_string(), "2ex");
    assert_eq!(parse("2EX").to_string(), "2ex");
    assert_eq!(parse("calc(2ex + 1px)").to_string(), "calc(1px + 2ex)");
}

#[test]
fn ex_waits_for_the_resolved_x_height() {
    let viewport = ViewportSizes::uniform(800.0, 600.0);
    let value = parse("calc(2ex + 1px)");
    let unresolved = value.resolve_relative(RelativeLengthEnvironment::viewport(viewport));
    assert_eq!(unresolved.to_string(), "calc(1px + 2ex)");
    let resolved = unresolved
        .resolve_relative(RelativeLengthEnvironment::viewport(viewport).with_x_height(7.0));
    assert!((resolved.to_px(16.0, 16.0, 0.0) - 15.0).abs() < 0.001);
}

#[test]
fn ex_takes_half_an_em_without_a_font_metric() {
    assert!((parse("3ex").to_px(16.0, 16.0, 0.0) - 24.0).abs() < 0.001);
}

#[test]
fn ex_keeps_its_own_slot_beside_the_other_font_metrics() {
    let viewport = ViewportSizes::uniform(800.0, 600.0);
    let value = parse("calc(1ex + 1ch + 1cap + 1vw)");
    let resolved = value.resolve_relative(
        RelativeLengthEnvironment::viewport(viewport)
            .with_ch_advance(5.0)
            .with_cap_height(11.0)
            .with_x_height(7.0),
    );
    assert!((resolved.to_px(16.0, 16.0, 0.0) - 31.0).abs() < 0.001);
}
