// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The W3C selector JSON (`wire`) pinned to the form Mere's eidetic bridge
//! stored before the projection moved here.
#![cfg(feature = "wire")]

use fleece::w3c::{self, SelectorError};
use fleece::{FragmentSelector, TextAnchor, TextPositionSelector, TextQuoteSelector};

/// Captured from mere-gather's eidetic bridge on 2026-12-11.
const STORED_V1: &str = include_str!("fixtures/w3c_selectors_v1.json");

fn anchor() -> TextAnchor {
    TextAnchor {
        position: TextPositionSelector { start: 17, end: 32 },
        quote: TextQuoteSelector {
            exact: "durable passage".into(),
            prefix: "Bridge proof The ".into(),
            suffix: " is preserved with selectors.".into(),
        },
    }
}

#[test]
fn selector_json_matches_the_stored_form_byte_for_byte() {
    let (position, quote, fragment) = w3c::anchor_selectors(&anchor());
    let values = vec![
        serde_json::to_value(position).unwrap(),
        serde_json::to_value(quote).unwrap(),
        serde_json::to_value(fragment).unwrap(),
    ];
    assert_eq!(
        serde_json::to_string(&values).unwrap(),
        STORED_V1.trim_end()
    );
}

#[test]
fn stored_selectors_lower_back_to_the_anchor() {
    let values: Vec<serde_json::Value> = serde_json::from_str(STORED_V1).unwrap();
    let position: w3c::TextPositionSelector = serde_json::from_value(values[0].clone()).unwrap();
    let quote: w3c::TextQuoteSelector = serde_json::from_value(values[1].clone()).unwrap();
    let fragment: w3c::FragmentSelector = serde_json::from_value(values[2].clone()).unwrap();
    assert_eq!(
        w3c::anchor_from_selectors(position, quote, fragment),
        Ok(anchor())
    );
}

#[test]
fn lowering_refuses_wrong_types_foreign_fragments_and_disagreeing_ranges() {
    let (position, quote, fragment) = w3c::anchor_selectors(&anchor());

    let mut renamed = position.clone();
    renamed.selector_type = "TextQuoteSelector".into();
    assert!(matches!(
        TextPositionSelector::try_from(renamed),
        Err(SelectorError::WrongType { .. })
    ));

    let mut foreign = fragment.clone();
    foreign.conforms_to = "http://tools.ietf.org/rfc/rfc3236".into();
    assert!(matches!(
        FragmentSelector::try_from(foreign),
        Err(SelectorError::NotRfc5147(_))
    ));

    let mut malformed = fragment.clone();
    malformed.value = "line=1,2".into();
    assert!(matches!(
        FragmentSelector::try_from(malformed),
        Err(SelectorError::BadFragment(_))
    ));

    let shifted = w3c::FragmentSelector::from(FragmentSelector::new(18, 32));
    assert_eq!(
        w3c::anchor_from_selectors(position, quote, shifted),
        Err(SelectorError::RangesDisagree)
    );
}
