// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn source(bytes: &[u8]) -> Source<'_> {
    Source {
        file: SourceFileKey(2),
        revision: SourceRevision(6),
        bytes,
    }
}

fn patch(splices: Vec<Splice>) -> Patch {
    Patch {
        file: SourceFileKey(2),
        base: SourceRevision(6),
        splices,
    }
}

fn splice(bytes: Range<usize>, expect: &[u8], replace: &[u8]) -> Splice {
    Splice {
        bytes,
        expect: expect.into(),
        replace: replace.into(),
    }
}

// A fixed seed per case enables reproduction without an external dependency.
fn next(seed: &mut u64, bound: usize) -> usize {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    ((*seed >> 32) as usize) % bound
}

#[test]
fn generated_utf8_splices_match_an_independent_reverse_edit_model() {
    let fragments = ["a", "é", "字", "𐐀", "\r\n", "\n", " ", "\r"];
    for case in 0..2048 {
        let mut seed = case;
        let mut original = String::from("\u{feff}");
        let mut bounds = vec![original.len()];
        for _ in 0..32 {
            original.push_str(fragments[next(&mut seed, fragments.len())]);
            bounds.push(original.len());
        }

        let mut edits = Vec::new();
        let mut cursor = 0;
        while cursor < bounds.len() - 1 {
            cursor = (cursor + next(&mut seed, 5)).min(bounds.len() - 1);
            let start = bounds[cursor];
            for _ in 0..next(&mut seed, 3) {
                edits.push(splice(start..start, b"", b"*"));
            }
            let width = 1 + next(&mut seed, 4);
            cursor = (cursor + width).min(bounds.len() - 1);
            let end = bounds[cursor];
            edits.push(splice(
                start..end,
                &original.as_bytes()[start..end],
                fragments[next(&mut seed, fragments.len())].as_bytes(),
            ));
        }

        let mut expected = original.as_bytes().to_vec();
        for edit in edits.iter().rev() {
            expected.splice(edit.bytes.clone(), edit.replace.iter().copied());
        }
        let patch = patch(edits);
        let applied = patch
            .apply_with_boundaries(source(original.as_bytes()), |offset| {
                original.is_char_boundary(offset) && offset >= 3
            })
            .unwrap();
        assert_eq!(applied.bytes(), expected, "case {case}");
        for pair in bounds.windows(2) {
            let range = pair[0]..pair[1];
            let touched = patch.splices.iter().any(|edit| {
                edit.replace != edit.expect
                    && edit.bytes.start < range.end
                    && range.start < edit.bytes.end
            });
            if touched {
                assert_eq!(
                    applied.translate_untouched_range(range),
                    None,
                    "case {case}"
                );
            } else {
                let translated = applied.translate_untouched_range(range.clone()).unwrap();
                assert_eq!(
                    &applied.bytes()[translated],
                    &original.as_bytes()[range],
                    "case {case}"
                );
            }
        }
        assert_eq!(&applied.bytes()[0..3], "\u{feff}".as_bytes());
    }
}

#[test]
fn same_offset_insertions_precede_the_replacement_in_list_order() {
    let patch = patch(vec![
        splice(1..1, b"", b"B"),
        splice(1..1, b"", b"C"),
        splice(1..2, b"a", b"D"),
        splice(3..3, b"", b"F"),
    ]);
    let applied = patch.apply(source(b"AaE")).unwrap();
    assert_eq!(applied.bytes(), b"ABCDEF");
    assert_eq!(applied.translate_untouched_range(0..1), Some(0..1));
    assert_eq!(applied.translate_untouched_range(1..2), None);
    assert_eq!(applied.translate_untouched_range(2..3), Some(4..5));
    assert_eq!(applied.translate_untouched_range(3..3), Some(6..6));
}

#[test]
fn stale_expect_and_revision_are_rejected_before_a_candidate_exists() {
    let patch = patch(vec![splice(0..1, b"a", b"b"), splice(2..3, b"d", b"e")]);
    assert_eq!(
        patch.apply(source(b"abc")).unwrap_err(),
        PatchError::StaleBytes { splice: 1 }
    );
    let other_revision = Source {
        revision: SourceRevision(7),
        ..source(b"abd")
    };
    assert!(matches!(
        patch.apply(other_revision),
        Err(PatchError::StaleRevision { .. })
    ));
    let other_file = Source {
        file: SourceFileKey(3),
        ..source(b"abd")
    };
    assert!(matches!(
        patch.apply(other_file),
        Err(PatchError::WrongFile { .. })
    ));
}

#[test]
fn overlapping_out_of_order_and_out_of_bounds_splices_are_rejected() {
    for edits in [
        vec![splice(0..2, b"ab", b""), splice(1..2, b"b", b"x")],
        vec![splice(2..2, b"", b"x"), splice(1..1, b"", b"y")],
        vec![splice(1..2, b"b", b"x"), splice(1..1, b"", b"y")],
    ] {
        assert_eq!(
            patch(edits).apply(source(b"abc")).unwrap_err(),
            PatchError::OutOfOrderOrOverlapping { splice: 1 }
        );
    }
    for range in [Range { start: 2, end: 1 }, 2..4, 4..4] {
        assert_eq!(
            patch(vec![splice(range, b"", b"x")])
                .apply(source(b"abc"))
                .unwrap_err(),
            PatchError::RangeOutOfBounds { splice: 0 }
        );
    }
}

#[test]
fn an_adapter_can_refuse_edits_inside_the_bom_or_a_multibyte_character() {
    let original = "\u{feff}xé𐐀\r\n";
    for offset in [0, 1, 2, 5, 7, 8, 9] {
        let patch = patch(vec![splice(offset..offset, b"", b"x")]);
        assert_eq!(
            patch
                .apply_with_boundaries(source(original.as_bytes()), |offset| {
                    offset >= 3 && original.is_char_boundary(offset)
                })
                .unwrap_err(),
            PatchError::InvalidBoundary { splice: 0, offset }
        );
    }
}

#[test]
fn no_op_returns_original_storage_and_needs_no_write() {
    let original = b"\xef\xbb\xbfunchanged\r\nstill\n";
    for edits in [
        vec![],
        vec![
            splice(3..12, b"unchanged", b"unchanged"),
            splice(12..12, b"", b""),
        ],
    ] {
        let patch = patch(edits);
        let applied = patch.apply(source(original)).unwrap();
        assert!(!applied.changed());
        assert_eq!(
            applied.translate_untouched_range(0..original.len()),
            Some(0..original.len())
        );
        let Cow::Borrowed(bytes) = applied.into_bytes() else {
            panic!("no-op copied source")
        };
        assert!(std::ptr::eq(bytes.as_ptr(), original.as_ptr()));
    }
}
