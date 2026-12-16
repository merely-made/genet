// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use encoding_rs::{SHIFT_JIS, WINDOWS_1252};

use super::*;

fn map(bytes: &[u8], encoding: &'static Encoding) -> MappedHtmlDocument {
    decode_html_document_with_map(
        bytes,
        None,
        HtmlDecodeOptions {
            override_encoding: Some(encoding),
            ..Default::default()
        },
    )
}

fn check_spans(mapped: &MappedHtmlDocument, spans: &[(Range<usize>, Range<usize>)]) {
    for (decoded, original) in spans {
        assert_eq!(
            mapped.original_range(decoded.clone()),
            Some(OriginalRange {
                bytes: original.clone(),
                editable: true,
            })
        );
        assert_eq!(mapped.decoded_offset(original.start), Some(decoded.start));
        assert_eq!(mapped.decoded_offset(original.end), Some(decoded.end));
    }
}

#[test]
fn literal_replacement_character_is_editable_in_utf8_with_or_without_bom() {
    for (source, bom) in [("aé\u{fffd}", 0), ("\u{feff}aé\u{fffd}", 3)] {
        let mapped = map(source.as_bytes(), UTF_8);
        assert_eq!(mapped.document().source, "aé\u{fffd}");
        assert!(mapped.units.is_none());
        check_spans(
            &mapped,
            &[
                (0..1, bom..bom + 1),
                (1..3, bom + 1..bom + 3),
                (3..6, bom + 3..bom + 6),
            ],
        );
        assert_eq!(mapped.decoded_offset(bom + 2), None);
        assert_eq!(mapped.original_range(1..2), None);
        assert_eq!(
            mapped.encode_edit(1..3, "字"),
            Ok((bom + 1..bom + 3, "字".as_bytes().into()))
        );
    }
}

#[test]
fn utf16_endianness_and_surrogate_boundaries_survive_replacement() {
    for (encoding, bom, encoded_zh) in [
        (UTF_16LE, [0xff, 0xfe], [0x57, 0x5b]),
        (UTF_16BE, [0xfe, 0xff], [0x5b, 0x57]),
    ] {
        let mut bytes = bom.to_vec();
        for word in "a𐐀z".encode_utf16() {
            bytes.extend(if encoding == UTF_16LE {
                word.to_le_bytes()
            } else {
                word.to_be_bytes()
            });
        }
        let mapped = map(&bytes, UTF_8);
        assert_eq!(mapped.document().source, "a𐐀z");
        assert_eq!(mapped.document().encoding.encoding, encoding);
        check_spans(&mapped, &[(0..1, 2..4), (1..5, 4..8), (5..6, 8..10)]);
        assert_eq!(mapped.decoded_offset(0), None);
        assert_eq!(mapped.decoded_offset(6), None);
        assert_eq!(
            mapped.encode_edit(1..5, "字"),
            Ok((4..8, encoded_zh.into()))
        );
    }
}

#[test]
fn windows_1252_edits_keep_original_character_width_and_refuse_unrepresentable_text() {
    let mapped = map(b"a\x80z", WINDOWS_1252);
    assert_eq!(mapped.document().source, "a€z");
    check_spans(&mapped, &[(0..1, 0..1), (1..4, 1..2), (4..5, 2..3)]);
    assert_eq!(mapped.encode_edit(1..4, "é"), Ok((1..2, vec![0xe9])));
    assert_eq!(
        mapped.encode_edit(1..4, "字"),
        Err(HtmlEditError::UnrepresentableText)
    );
}

#[test]
fn shift_jis_preserves_lead_and_trail_byte_ranges() {
    let mapped = map(b"a\x82\xa0z", SHIFT_JIS);
    assert_eq!(mapped.document().source, "aあz");
    check_spans(&mapped, &[(0..1, 0..1), (1..4, 1..3), (4..5, 3..4)]);
    assert_eq!(mapped.decoded_offset(2), None);
    assert_eq!(mapped.encode_edit(1..4, "い"), Ok((1..3, vec![0x82, 0xa2])));
    assert_eq!(
        mapped.encode_edit(1..4, "💬"),
        Err(HtmlEditError::UnrepresentableText)
    );
}

#[test]
fn malformed_utf8_and_shift_jis_map_only_the_bytes_the_decoder_replaced() {
    for (input, encoding, malformed) in [
        (&b"a\xe2\x82z"[..], UTF_8, 1..3),
        (&b"a\x82 z"[..], SHIFT_JIS, 1..2),
        (&b"a\x82"[..], SHIFT_JIS, 1..2),
    ] {
        let mapped = map(input, encoding);
        assert!(mapped.document().source.starts_with("a\u{fffd}"));
        assert_eq!(
            mapped.original_range(1..4),
            Some(OriginalRange {
                bytes: malformed.clone(),
                editable: false,
            })
        );
        assert_eq!(
            mapped.encode_edit(1..4, "x"),
            Err(HtmlEditError::UneditableRange)
        );
        assert_eq!(mapped.decoded_offset(malformed.end), Some(4));
        if mapped.document().source.len() > 4 {
            assert_eq!(
                mapped.original_range(4..5),
                Some(OriginalRange {
                    bytes: malformed.end..malformed.end + 1,
                    editable: true,
                })
            );
        }
    }
}

#[test]
fn malformed_utf16_does_not_absorb_the_next_code_unit_or_a_trailing_byte() {
    let mapped = map(b"\xff\xfe\x00\xd8a\x00\x00", UTF_8);
    assert_eq!(mapped.document().source, "\u{fffd}a\u{fffd}");
    assert_eq!(
        mapped.original_range(0..3),
        Some(OriginalRange {
            bytes: 2..4,
            editable: false
        })
    );
    check_spans(&mapped, &[(3..4, 4..6)]);
    assert_eq!(
        mapped.original_range(4..7),
        Some(OriginalRange {
            bytes: 6..7,
            editable: false
        })
    );
}
