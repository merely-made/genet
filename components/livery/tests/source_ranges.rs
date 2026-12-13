// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use std::fs;
use std::ops::Range;
use std::path::Path;

use livery::cascade::{Origin, parse_declaration_block};
use livery::css_source::{RuleRanges, parse_declarations_with_ranges};
use livery::stylesheet::Stylesheet;

fn check_ranges(source: &str, rules: &[RuleRanges], previous_end: &mut usize) {
    for rule in rules {
        check_range(source, previous_end, &rule.prelude);
        for authored in &rule.declarations {
            let ranges = &authored.ranges;
            check_range(source, previous_end, &ranges.name);
            check_range(source, previous_end, &ranges.value);
            let priority = ranges
                .priority
                .as_ref()
                .map(|range| {
                    check_range(source, previous_end, range);
                    &source[range.clone()]
                })
                .unwrap_or("");
            let candidate = format!(
                "{}:{} {priority}",
                &source[ranges.name.clone()],
                &source[ranges.value.clone()]
            );
            let reparsed = parse_declarations_with_ranges(&candidate);
            assert_eq!(reparsed.len(), 1, "{candidate:?}");
            assert_eq!(reparsed[0].parsed, authored.parsed, "{candidate:?}");
        }
        check_ranges(source, &rule.children, previous_end);
    }
}

fn check_range(source: &str, previous_end: &mut usize, range: &Range<usize>) {
    assert!(
        source.get(range.clone()).is_some(),
        "range {range:?} in file len {}",
        source.len()
    );
    assert!(
        *previous_end <= range.start,
        "previous end {} overlaps {range:?}",
        *previous_end
    );
    *previous_end = range.end;
}

#[test]
fn comments_and_shorthands_preserve_one_original_occurrence() {
    let source = "/*sheet*/ @media (min-width: 0px) { p /*selector*/ > .q { margin: 1px/** @comment */ 2px !ImPoRtAnT; --keep: x/** removed text */y; } }";
    let sheet = Stylesheet::parse(source, Origin::Author);
    let media = &sheet.source_ranges()[0];
    let rule = &media.children[0];
    assert_eq!(&source[media.prelude.clone()], "@media (min-width: 0px)");
    assert_eq!(&source[rule.prelude.clone()], "p /*selector*/ > .q");
    assert_eq!(
        &source[rule.declarations[0].ranges.value.clone()],
        "1px/** @comment */ 2px"
    );
    assert_eq!(
        &source[rule.declarations[0].ranges.priority.clone().unwrap()],
        "!ImPoRtAnT"
    );
    assert_eq!(
        &source[rule.declarations[1].ranges.value.clone()],
        "x/** removed text */y"
    );
    assert_eq!(rule.declarations[1].parsed.value, "x/**/y");
    let block = sheet.rules()[0].declaration_block();
    assert_eq!(block.declaration_occurrences, [0, 0, 0, 0]);
    assert_eq!(block.custom_occurrences, [1]);
    assert_eq!(block.authored, rule.declarations);
    check_ranges(source, sheet.source_ranges(), &mut 0);
}

#[test]
fn inline_ranges_are_relative_to_the_decoded_attribute_and_keep_comments() {
    // The HTML tokenizer's decoded value of:
    // style='--link: url("?a&amp;b")/**separator*/x; opacity: .5'
    let decoded = "--link: url(\"?a&b\")/**separator*/x; opacity: .5";
    let block = parse_declaration_block(decoded);
    let first = &block.authored[0];
    assert_eq!(&decoded[first.ranges.name.clone()], "--link");
    assert_eq!(
        &decoded[first.ranges.value.clone()],
        "url(\"?a&b\")/**separator*/x"
    );
    assert_eq!(&decoded[block.authored[1].ranges.value.clone()], ".5");
}

fn walk_wpt(directory: &Path, files: &mut usize) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            walk_wpt(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "css") {
            let bytes = fs::read(&path).unwrap();
            // WPT uses a few non-UTF-8 fixtures to test sheet decoder behavior.
            // Livery's contract starts after decode; check the decoded parser
            // input even on those files rather than skipping fixtures.
            let source = String::from_utf8_lossy(&bytes);
            let outcome = std::panic::catch_unwind(|| {
                let sheet = Stylesheet::parse(&source, Origin::Author);
                check_ranges(&source, sheet.source_ranges(), &mut 0);
                for rule in sheet.rules() {
                    for declaration in &rule.declaration_block().authored {
                        assert!(source.get(declaration.ranges.value.clone()).is_some());
                    }
                }
            });
            assert!(outcome.is_ok(), "source ranges in {}", path.display());
            *files += 1;
        }
    }
}

#[test]
fn wpt_css_ranges_are_ordered_in_bounds_and_reparse() {
    let wpt = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/wpt");
    let mut files = 0;
    walk_wpt(&wpt, &mut files);
    assert!(files >= 570, "tested only {files} CSS fixtures");
    println!("checked {files} WPT CSS fixtures");
}

#[test]
fn draft_validation_refuses_broken_css_without_refusing_unknown_properties() {
    use livery::css_source::stylesheet_draft_diagnostics as diagnostics;

    let previous = "p { color: red }";
    let valid = r#"p { color: blue; unknown-property: not-our-business; --url: url(https://example.test/a); content: "}"; }"#;
    assert!(diagnostics(previous, valid).is_empty());
    for broken in [
        "p { color: blue",
        "p { color: blue } /* unclosed",
        "p { content: \"unclosed }",
        "p { color: keep-it-purple-ish }",
        "p { color-blue }",
    ] {
        assert!(
            !diagnostics(previous, broken).is_empty(),
            "accepted {broken:?}"
        );
    }
    // Existing ignored declarations are not newly broken by an unrelated edit.
    assert!(
        diagnostics(
            "p { color: nonsense; opacity: .5 }",
            "p { color: nonsense; opacity: 1 }"
        )
        .is_empty()
    );
}
