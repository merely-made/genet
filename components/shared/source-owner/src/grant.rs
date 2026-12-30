//! The owner keeps the immutable before image, file key and actual offsets.
//! A portable proposal supplies only a window number and relative bytes.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::{LocalSourceError, LocalSourceOwner, Patch, SourceFileKey, SourceRevision};
use source_splice::{PatchError, Splice};

pub struct ByteGrant {
    file: SourceFileKey,
    revision: SourceRevision,
    original: Arc<[u8]>,
    windows: Vec<Range<usize>>,
}

#[derive(Clone, Debug)]
pub struct ByteSplice<'a> {
    pub window: u32,
    pub bytes: Range<u64>,
    pub replacement: &'a [u8],
}

#[derive(Debug)]
pub enum GrantError {
    OutsideGrant,
    Ambiguous,
    Stale,
    Patch(PatchError),
    Owner(LocalSourceError),
}

impl fmt::Display for GrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutsideGrant => f.write_str("outside granted source bytes"),
            Self::Ambiguous => f.write_str("empty grant or overlapping source ranges"),
            Self::Stale => f.write_str("source owner or working revision changed"),
            Self::Patch(e) => e.fmt(f),
            Self::Owner(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for GrantError {}

impl LocalSourceOwner {
    /// Capture ordered windows; empty windows can grant a particular insertion point.
    ///
    /// # Errors
    /// Refuse unknown files, ambiguous windows and ranges beyond the working source.
    pub fn grant_bytes(
        &self,
        file: SourceFileKey,
        windows: Vec<Range<usize>>,
    ) -> Result<ByteGrant, GrantError> {
        let base = &self.files.get(&file).ok_or(GrantError::Stale)?.working;
        if windows.is_empty()
            || windows
                .windows(2)
                .any(|w| w[0].end > w[1].start || w[0].start == w[1].start)
        {
            return Err(GrantError::Ambiguous);
        }
        if windows.iter().any(|r| base.bytes.get(r.clone()).is_none()) {
            return Err(GrantError::OutsideGrant);
        }
        Ok(ByteGrant {
            file,
            revision: base.id,
            original: base.bytes.clone(),
            windows,
        })
    }

    /// Convert a proposal to the exact patch available for review.
    ///
    /// # Errors
    /// Refuse a reopened or changed file, ambiguous edits and out-of-grant offsets.
    pub fn check_bytes<'a>(
        &self,
        grant: &ByteGrant,
        edits: impl IntoIterator<Item = ByteSplice<'a>>,
    ) -> Result<Patch, GrantError> {
        let working = &self
            .files
            .get(&grant.file)
            .ok_or(GrantError::Stale)?
            .working;
        if working.id != grant.revision || !Arc::ptr_eq(&grant.original, &working.bytes) {
            return Err(GrantError::Stale);
        }
        let mut splices = edits
            .into_iter()
            .map(|e| grant.splice(e))
            .collect::<Result<Vec<_>, _>>()?;
        splices.sort_by_key(|e| e.bytes.start);
        if splices.windows(2).any(|pair| {
            let (a, b) = (&pair[0].bytes, &pair[1].bytes);
            a.start == b.start || a.end > b.start
        }) {
            return Err(GrantError::Ambiguous);
        }
        Ok(Patch {
            file: grant.file,
            base: grant.revision,
            splices,
        })
    }

    /// Recheck the frozen grant and install exactly one working revision.
    /// The normal snapshot/stage/commit path still owns any file write.
    ///
    /// # Errors
    /// Refuse a stale grant, invalid patch, allocation failure or version overflow.
    pub fn apply_bytes<'a>(
        &mut self,
        grant: &ByteGrant,
        edits: impl IntoIterator<Item = ByteSplice<'a>>,
    ) -> Result<SourceRevision, GrantError> {
        let patch = self.check_bytes(grant, edits)?;
        let source = self.working(grant.file).ok_or(GrantError::Stale)?;
        let applied = patch.apply(source).map_err(GrantError::Patch)?;
        if !applied.changed() {
            return Ok(grant.revision);
        }
        self.edit(
            grant.file,
            grant.revision,
            applied.into_bytes().into_owned().into(),
        )
        .map_err(GrantError::Owner)
    }
}

impl ByteGrant {
    pub fn file(&self) -> SourceFileKey {
        self.file
    }

    pub fn revision(&self) -> SourceRevision {
        self.revision
    }

    pub fn ranges(&self) -> &[Range<usize>] {
        &self.windows
    }

    pub fn windows(&self) -> impl Iterator<Item = &[u8]> {
        self.windows.iter().map(|w| &self.original[w.clone()])
    }

    fn splice(&self, edit: ByteSplice<'_>) -> Result<Splice, GrantError> {
        let window = self
            .windows
            .get(edit.window as usize)
            .ok_or(GrantError::OutsideGrant)?;
        let offset = |n| {
            usize::try_from(n)
                .ok()
                .filter(|&i| i <= window.len())
                .map(|i| window.start + i)
                .ok_or(GrantError::OutsideGrant)
        };
        let bytes = offset(edit.bytes.start)?..offset(edit.bytes.end)?;
        let expect = self
            .original
            .get(bytes.clone())
            .ok_or(GrantError::OutsideGrant)?
            .into();
        Ok(Splice {
            bytes,
            expect,
            replace: edit.replacement.into(),
        })
    }
}
