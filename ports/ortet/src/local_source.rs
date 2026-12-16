// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Source custody for Ortet's local-file authoring. The engine works with file
//! keys and revisions; only this owner opens or replaces a path.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use source_splice::{Source, SourceFileKey, SourceRevision};
use tempfile::NamedTempFile;

#[derive(Debug)]
pub enum LocalSourceError {
    UnknownFile(SourceFileKey),
    StaleRevision {
        expected: SourceRevision,
        actual: SourceRevision,
    },
    ExternalChange(PathBuf),
    RevisionExhausted,
    Io(io::Error),
}

impl fmt::Display for LocalSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFile(file) => write!(f, "unknown source file {}", file.0),
            Self::StaleRevision { expected, actual } => {
                write!(f, "expected revision {}, found {}", expected.0, actual.0)
            },
            Self::ExternalChange(path) => write!(f, "{} changed on disk", path.display()),
            Self::RevisionExhausted => f.write_str("local source revision space exhausted"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl Error for LocalSourceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for LocalSourceError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Clone)]
struct Revision {
    id: SourceRevision,
    bytes: Arc<[u8]>,
}

struct File {
    path: PathBuf,
    working: Revision,
    durable: Revision,
}

#[derive(Default)]
pub struct LocalSourceOwner {
    next_file: u64,
    files: BTreeMap<SourceFileKey, File>,
}

/// One frozen file revision. Staging it elsewhere does not prevent subsequent
/// edits to the owner's working buffer.
pub struct SaveSnapshot {
    file: SourceFileKey,
    path: PathBuf,
    original: Revision,
    candidate: Revision,
}

pub struct StagedSave {
    snapshot: SaveSnapshot,
    replacement: Option<NamedTempFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveAcknowledgement {
    pub file: SourceFileKey,
    pub revision: SourceRevision,
    pub wrote_file: bool,
}

impl LocalSourceOwner {
    /// Open a regular local file. Two paths resolving to the same path in the
    /// file system share its working buffer and revisions.
    pub fn open(&mut self, path: &Path) -> Result<SourceFileKey, LocalSourceError> {
        let path = path.canonicalize()?;
        if let Some((file, _)) = self.files.iter().find(|(_, entry)| entry.path == path) {
            return Ok(*file);
        }
        if !fs::metadata(&path)?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "source must be a regular file",
            )
            .into());
        }
        let revision = Revision {
            id: SourceRevision(0),
            bytes: fs::read(&path)?.into(),
        };
        let file = SourceFileKey(self.next_file);
        self.next_file = self
            .next_file
            .checked_add(1)
            .ok_or(LocalSourceError::RevisionExhausted)?;
        self.files.insert(
            file,
            File {
                path,
                working: revision.clone(),
                durable: revision,
            },
        );
        Ok(file)
    }

    pub fn working(&self, file: SourceFileKey) -> Option<Source<'_>> {
        let working = &self.files.get(&file)?.working;
        Some(Source {
            file,
            revision: working.id,
            bytes: &working.bytes,
        })
    }

    pub fn durable_revision(&self, file: SourceFileKey) -> Option<SourceRevision> {
        Some(self.files.get(&file)?.durable.id)
    }

    pub fn is_dirty(&self, file: SourceFileKey) -> Option<bool> {
        let file = self.files.get(&file)?;
        Some(file.working.bytes != file.durable.bytes)
    }

    /// Adopt a validated working buffer, refusing edits against a stale buffer.
    pub fn edit(
        &mut self,
        file: SourceFileKey,
        expected: SourceRevision,
        bytes: Arc<[u8]>,
    ) -> Result<SourceRevision, LocalSourceError> {
        let working = &mut self
            .files
            .get_mut(&file)
            .ok_or(LocalSourceError::UnknownFile(file))?
            .working;
        ensure_revision(expected, working.id)?;
        if working.bytes != bytes {
            let id = SourceRevision(
                working
                    .id
                    .0
                    .checked_add(1)
                    .ok_or(LocalSourceError::RevisionExhausted)?,
            );
            *working = Revision { id, bytes };
        }
        Ok(working.id)
    }

    pub fn snapshot(
        &self,
        file: SourceFileKey,
        expected_durable: SourceRevision,
    ) -> Result<SaveSnapshot, LocalSourceError> {
        let entry = self
            .files
            .get(&file)
            .ok_or(LocalSourceError::UnknownFile(file))?;
        ensure_revision(expected_durable, entry.durable.id)?;
        Ok(SaveSnapshot {
            file,
            path: entry.path.clone(),
            original: entry.durable.clone(),
            candidate: entry.working.clone(),
        })
    }

    /// Compare the frozen revision with the current owner and disk state, then
    /// publish one staged file and acknowledge only that revision. Failed
    /// writes leave the working buffer and durable revision unchanged.
    ///
    /// The rename is atomic on the destination volume. An unrelated process can
    /// still change the file between the comparison and rename, or afterwards;
    /// this is not a filesystem compare-and-swap.
    pub fn commit(&mut self, staged: StagedSave) -> Result<SaveAcknowledgement, LocalSourceError> {
        let StagedSave {
            snapshot,
            replacement,
        } = staged;
        let file = self
            .files
            .get_mut(&snapshot.file)
            .ok_or(LocalSourceError::UnknownFile(snapshot.file))?;
        ensure_revision(snapshot.original.id, file.durable.id)?;
        if !Arc::ptr_eq(&snapshot.original.bytes, &file.durable.bytes) || snapshot.path != file.path
        {
            return Err(LocalSourceError::ExternalChange(file.path.clone()));
        }
        let observed = match fs::read(&file.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(LocalSourceError::ExternalChange(file.path.clone()));
            },
            Err(error) => return Err(error.into()),
        };
        if observed.as_slice() != file.durable.bytes.as_ref() {
            return Err(LocalSourceError::ExternalChange(file.path.clone()));
        }
        let wrote_file = replacement.is_some();
        if let Some(replacement) = replacement {
            replacement
                .persist(&file.path)
                .map_err(|error| error.error)?;
        }
        file.durable = snapshot.candidate;
        Ok(SaveAcknowledgement {
            file: snapshot.file,
            revision: file.durable.id,
            wrote_file,
        })
    }
}

fn ensure_revision(
    expected: SourceRevision,
    actual: SourceRevision,
) -> Result<(), LocalSourceError> {
    if expected == actual {
        Ok(())
    } else {
        Err(LocalSourceError::StaleRevision { expected, actual })
    }
}

impl SaveSnapshot {
    /// Sync replacement bytes into a temporary file beside the destination.
    /// An uncommitted stage is removed on drop. A byte-identical snapshot
    /// creates no temporary file. Directory-entry survival on power loss is
    /// not guaranteed by this portable replace protocol.
    pub fn stage(self) -> Result<StagedSave, LocalSourceError> {
        let replacement = if self.original.bytes == self.candidate.bytes {
            None
        } else {
            let directory = self.path.parent().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "source path has no parent")
            })?;
            let mut temp = NamedTempFile::new_in(directory)?;
            temp.write_all(&self.candidate.bytes)?;
            temp.as_file()
                .set_permissions(fs::metadata(&self.path)?.permissions())?;
            temp.as_file().sync_all()?;
            Some(temp)
        };
        Ok(StagedSave {
            snapshot: self,
            replacement,
        })
    }
}

#[cfg(test)]
mod tests;
