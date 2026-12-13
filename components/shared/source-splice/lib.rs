// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Byte-preserving edits to an owner-supplied source revision. This crate
//! neither parses the document nor writes files.

#![forbid(unsafe_code)]

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

mod pieces;
pub use pieces::*;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SourceFileKey(pub u64);

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SourceRevision(pub u64);

#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub file: SourceFileKey,
    pub revision: SourceRevision,
    pub bytes: &'a [u8],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Splice {
    pub bytes: Range<usize>,
    pub expect: Box<[u8]>,
    pub replace: Box<[u8]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Patch {
    pub file: SourceFileKey,
    pub base: SourceRevision,
    /// In base coordinates. Same-offset insertions are applied in list order.
    /// At a replacement's start, insertions must precede the replacement.
    pub splices: Vec<Splice>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PatchError {
    WrongFile {
        expected: SourceFileKey,
        actual: SourceFileKey,
    },
    StaleRevision {
        expected: SourceRevision,
        actual: SourceRevision,
    },
    RangeOutOfBounds {
        splice: usize,
    },
    OutOfOrderOrOverlapping {
        splice: usize,
    },
    InvalidBoundary {
        splice: usize,
        offset: usize,
    },
    StaleBytes {
        splice: usize,
    },
    OutputTooLarge,
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongFile { expected, actual } => {
                write!(f, "expected file {}, found {}", expected.0, actual.0)
            },
            Self::StaleRevision { expected, actual } => {
                write!(f, "expected revision {}, found {}", expected.0, actual.0)
            },
            Self::RangeOutOfBounds { splice } => write!(f, "splice {splice} is out of bounds"),
            Self::OutOfOrderOrOverlapping { splice } => {
                write!(
                    f,
                    "splice {splice} is out of order or overlaps a previous splice"
                )
            },
            Self::InvalidBoundary { splice, offset } => {
                write!(
                    f,
                    "splice {splice} splits the source encoding at byte {offset}"
                )
            },
            Self::StaleBytes { splice } => write!(f, "splice {splice} has stale expected bytes"),
            Self::OutputTooLarge => f.write_str("patched source is too large"),
        }
    }
}

impl std::error::Error for PatchError {}

impl Patch {
    /// Apply a patch to opaque bytes. Text adapters should use
    /// [`Self::apply_with_boundaries`] and encode replacements before calling.
    pub fn apply<'a>(&'a self, source: Source<'a>) -> Result<AppliedPatch<'a>, PatchError> {
        self.apply_with_boundaries(source, |_| true)
    }

    /// Apply a patch only at boundaries admitted by the source adapter. The
    /// adapter still owns encoding of replacements and semantic validation.
    pub fn apply_with_boundaries<'a>(
        &'a self,
        source: Source<'a>,
        mut is_boundary: impl FnMut(usize) -> bool,
    ) -> Result<AppliedPatch<'a>, PatchError> {
        if self.file != source.file {
            return Err(PatchError::WrongFile {
                expected: self.file,
                actual: source.file,
            });
        }
        if self.base != source.revision {
            return Err(PatchError::StaleRevision {
                expected: self.base,
                actual: source.revision,
            });
        }

        let mut last_end = 0;
        let mut replacement_len = 0usize;
        let mut replaced_len = 0;
        let mut changed = false;
        for (splice, edit) in self.splices.iter().enumerate() {
            let original = source
                .bytes
                .get(edit.bytes.clone())
                .ok_or(PatchError::RangeOutOfBounds { splice })?;
            if last_end > edit.bytes.start {
                return Err(PatchError::OutOfOrderOrOverlapping { splice });
            }
            for offset in [edit.bytes.start, edit.bytes.end] {
                if !is_boundary(offset) {
                    return Err(PatchError::InvalidBoundary { splice, offset });
                }
            }
            if original != edit.expect.as_ref() {
                return Err(PatchError::StaleBytes { splice });
            }
            changed |= edit.replace != edit.expect;
            last_end = edit.bytes.end;
            replaced_len += original.len();
            replacement_len = replacement_len
                .checked_add(edit.replace.len())
                .ok_or(PatchError::OutputTooLarge)?;
        }

        let bytes = if changed {
            let len = (source.bytes.len() - replaced_len)
                .checked_add(replacement_len)
                .ok_or(PatchError::OutputTooLarge)?;
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(len)
                .map_err(|_| PatchError::OutputTooLarge)?;
            let mut cursor = 0;
            for edit in &self.splices {
                bytes.extend_from_slice(&source.bytes[cursor..edit.bytes.start]);
                bytes.extend_from_slice(&edit.replace);
                cursor = edit.bytes.end;
            }
            bytes.extend_from_slice(&source.bytes[cursor..]);
            Cow::Owned(bytes)
        } else {
            Cow::Borrowed(source.bytes)
        };
        Ok(AppliedPatch {
            patch: self,
            original_len: source.bytes.len(),
            bytes,
        })
    }
}

#[derive(Clone, Debug)]
pub struct AppliedPatch<'a> {
    patch: &'a Patch,
    original_len: usize,
    bytes: Cow<'a, [u8]>,
}

impl<'a> AppliedPatch<'a> {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn changed(&self) -> bool {
        matches!(self.bytes, Cow::Owned(_))
    }

    /// `Borrowed` means every splice was a no-op and the owner need not write.
    pub fn into_bytes(self) -> Cow<'a, [u8]> {
        self.bytes
    }

    /// Move a surviving piece into the new byte coordinates. An insertion on
    /// its leading boundary precedes it; one at its trailing boundary follows
    /// it. A piece intersecting an actual edit needs fresh parser provenance.
    pub fn translate_untouched_range(&self, old: Range<usize>) -> Option<Range<usize>> {
        if old.end > self.original_len || old.start > old.end {
            return None;
        }
        let mut original_cursor = 0;
        let mut result_cursor = 0;
        for edit in &self.patch.splices {
            if edit.replace == edit.expect {
                continue;
            }
            if edit.bytes.end <= old.start {
                result_cursor += edit.bytes.start - original_cursor + edit.replace.len();
                original_cursor = edit.bytes.end;
            } else if edit.bytes.start >= old.end {
                break;
            } else {
                return None;
            }
        }
        let start = result_cursor + (old.start - original_cursor);
        Some(start..start + old.len())
    }
}

#[cfg(test)]
mod tests;
