// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Original byte coordinates for authoring a decoded HTML source. HTML
//! preprocessing and character reference expansion happen after this layer.

use std::fmt;
use std::ops::Range;

use encoding_rs::{DecoderResult, Encoding, ISO_2022_JP, REPLACEMENT, UTF_8, UTF_16BE, UTF_16LE};

use crate::html_encoding::{DecodedHtmlDocument, HtmlDecodeOptions, decode_html_document};

#[derive(Clone, Debug)]
pub struct MappedHtmlDocument {
    document: DecodedHtmlDocument,
    bom_len: usize,
    // None is the identity transform over valid UTF-8 after the BOM.
    units: Option<Vec<DecodedUnit>>,
}

#[derive(Clone, Debug)]
struct DecodedUnit {
    decoded: Range<usize>,
    original: Range<usize>,
    malformed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalRange {
    pub bytes: Range<usize>,
    pub editable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HtmlEditError {
    UnmappedBoundary,
    UneditableRange,
    UnrepresentableText,
}

impl fmt::Display for HtmlEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnmappedBoundary => "the decoded range splits a source unit or is out of bounds",
            Self::UneditableRange => "the source range is malformed or uses a stateful encoding",
            Self::UnrepresentableText => {
                "replacement text does not round trip in the source encoding"
            },
        })
    }
}

impl std::error::Error for HtmlEditError {}

/// Use the same encoding selection and decoded text as the ordinary parser.
/// The original bytes are not retained here; they belong to the file owner.
pub fn decode_html_document_with_map(
    bytes: &[u8],
    content_type: Option<&str>,
    options: HtmlDecodeOptions,
) -> MappedHtmlDocument {
    let document = decode_html_document(bytes, content_type, options);
    let bom_len = Encoding::for_bom(bytes).map_or(0, |(_, len)| len);
    let units =
        if document.encoding.encoding == UTF_8 && document.source.as_bytes() == &bytes[bom_len..] {
            None
        } else {
            Some(decode_units(bytes, bom_len, document.encoding.encoding))
        };
    MappedHtmlDocument {
        document,
        bom_len,
        units,
    }
}

impl MappedHtmlDocument {
    pub fn document(&self) -> &DecodedHtmlDocument {
        &self.document
    }

    /// Project decoded UTF-8 boundaries to an exact original-byte range.
    /// A decoder replacement is still inspectable as bytes, but not writable.
    pub fn original_range(&self, decoded: Range<usize>) -> Option<OriginalRange> {
        let source = &self.document.source;
        if decoded.start > decoded.end
            || !source.is_char_boundary(decoded.start)
            || !source.is_char_boundary(decoded.end)
        {
            return None;
        }
        let Some(units) = &self.units else {
            return Some(OriginalRange {
                bytes: (decoded.start + self.bom_len)..(decoded.end + self.bom_len),
                editable: true,
            });
        };

        let first = units.partition_point(|unit| unit.decoded.end <= decoded.start);
        let encoding = self.document.encoding.encoding;
        let independent = encoding != ISO_2022_JP && encoding != REPLACEMENT;
        if decoded.is_empty() {
            let start = if decoded.start == source.len() {
                units.last().map_or(self.bom_len, |unit| unit.original.end)
            } else {
                let unit = units.get(first)?;
                (unit.decoded.start == decoded.start).then_some(unit.original.start)?
            };
            return Some(OriginalRange {
                bytes: start..start,
                editable: independent,
            });
        }

        let last = units.partition_point(|unit| unit.decoded.end < decoded.end);
        let (start, end) = (units.get(first)?, units.get(last)?);
        if start.decoded.start != decoded.start || end.decoded.end != decoded.end {
            return None;
        }
        Some(OriginalRange {
            bytes: start.original.start..end.original.end,
            editable: independent && !units[first..=last].iter().any(|unit| unit.malformed),
        })
    }

    /// Decode an original-byte boundary. The bytes inside a BOM or an
    /// indivisible decoded unit do not have their own text position.
    pub fn decoded_offset(&self, original: usize) -> Option<usize> {
        let Some(units) = &self.units else {
            let offset = original.checked_sub(self.bom_len)?;
            return self
                .document
                .source
                .is_char_boundary(offset)
                .then_some(offset);
        };
        let after = units.partition_point(|unit| unit.original.end < original);
        let Some(unit) = units.get(after) else {
            return (units.is_empty() && original == self.bom_len).then_some(0);
        };
        if original == unit.original.start {
            Some(unit.decoded.start)
        } else if original == unit.original.end {
            Some(unit.decoded.end)
        } else {
            None
        }
    }

    /// Resolve and encode one replacement without inserting or removing a BOM.
    pub fn encode_edit(
        &self,
        decoded: Range<usize>,
        replacement: &str,
    ) -> Result<(Range<usize>, Vec<u8>), HtmlEditError> {
        let original = self
            .original_range(decoded)
            .ok_or(HtmlEditError::UnmappedBoundary)?;
        if !original.editable {
            return Err(HtmlEditError::UneditableRange);
        }
        let encoding = self.document.encoding.encoding;
        let encoded = if encoding == UTF_16LE {
            replacement
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect()
        } else if encoding == UTF_16BE {
            replacement
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect()
        } else {
            let (encoded, _, had_errors) = encoding.encode(replacement);
            if had_errors || encoding.decode_without_bom_handling(&encoded).0 != replacement {
                return Err(HtmlEditError::UnrepresentableText);
            }
            encoded.into_owned()
        };
        Ok((original.bytes, encoded))
    }
}

fn decode_units(bytes: &[u8], bom_len: usize, encoding: &'static Encoding) -> Vec<DecodedUnit> {
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut units = Vec::new();
    let mut decoded = 0;
    let mut unit_start = bom_len;
    let mut cursor = bom_len;
    let mut flush_pending = false;
    loop {
        // One new byte at a time keeps byte consumption attributable to the
        // next decoded unit, including decoders with buffered lead bytes.
        let last = !flush_pending && cursor == bytes.len();
        let end = if last || flush_pending {
            cursor
        } else {
            cursor + 1
        };
        flush_pending = false;
        let mut output = [0; 32];
        let (result, read, written) =
            decoder.decode_to_utf8_without_replacement(&bytes[cursor..end], &mut output, last);
        cursor += read;
        let malformed = match result {
            DecoderResult::Malformed(len, unread) => {
                // A malformed UTF-16 high surrogate can leave the *entire*
                // following BMP unit buffered. Drain that before taking a new
                // byte or its range would absorb the next character's lead.
                flush_pending = unread != 0;
                let end = cursor - usize::from(unread);
                Some(end - usize::from(len)..end)
            },
            DecoderResult::OutputFull => {
                unreachable!("one input byte and decoder state fit in 32 UTF-8 bytes")
            },
            DecoderResult::InputEmpty => None,
        };
        if written > 0 {
            let unit_end = malformed.as_ref().map_or(cursor, |bytes| bytes.start);
            units.push(DecodedUnit {
                decoded: decoded..decoded + written,
                original: unit_start..unit_end,
                malformed: false,
            });
            decoded += written;
            unit_start = unit_end;
        }
        if let Some(original) = malformed {
            let end = decoded + '\u{fffd}'.len_utf8();
            unit_start = original.end;
            units.push(DecodedUnit {
                decoded: decoded..end,
                original,
                malformed: true,
            });
            decoded = end;
        } else if last {
            break;
        }
    }
    units
}

#[cfg(test)]
mod tests;
