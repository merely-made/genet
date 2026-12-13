// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;
use tempfile::TempDir;

fn file() -> (TempDir, PathBuf, LocalSourceOwner, SourceFileKey) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.html");
    fs::write(&path, b"old").unwrap();
    let mut owner = LocalSourceOwner::default();
    let file = owner.open(&path).unwrap();
    (directory, path, owner, file)
}

fn edit(owner: &mut LocalSourceOwner, file: SourceFileKey, text: &[u8]) -> SourceRevision {
    let expected = owner.working(file).unwrap().revision;
    owner.edit(file, expected, text.into()).unwrap()
}

fn stage(owner: &LocalSourceOwner, file: SourceFileKey) -> StagedSave {
    owner
        .snapshot(file, owner.durable_revision(file).unwrap())
        .unwrap()
        .stage()
        .unwrap()
}

#[test]
fn an_edit_during_save_remains_dirty() {
    let (_dir, path, mut owner, file) = file();
    let first = edit(&mut owner, file, b"first");
    let frozen = owner.snapshot(file, SourceRevision(0)).unwrap();
    let second = edit(&mut owner, file, b"second");
    let staged = frozen.stage().unwrap();
    let ack = owner.commit(staged).unwrap();
    assert_eq!(
        ack,
        SaveAcknowledgement {
            file,
            revision: first,
            wrote_file: true
        }
    );
    assert_eq!(fs::read(&path).unwrap(), b"first");
    assert_eq!(owner.working(file).unwrap().revision, second);
    assert_eq!(owner.working(file).unwrap().bytes, b"second");
    assert_eq!(owner.is_dirty(file), Some(true));

    let next = stage(&owner, file);
    assert_eq!(owner.commit(next).unwrap().revision, second);
    assert_eq!(fs::read(&path).unwrap(), b"second");
    assert_eq!(owner.is_dirty(file), Some(false));
}

#[test]
fn refuses_stale_revisions_and_an_external_write_without_losing_local_bytes() {
    let (_dir, path, mut owner, file) = file();
    let first = edit(&mut owner, file, b"first");
    assert!(
        matches!(owner.edit(file, SourceRevision(0), b"stale".as_slice().into()),
        Err(LocalSourceError::StaleRevision { expected: SourceRevision(0), actual }) if actual == first)
    );
    let stale = stage(&owner, file);
    let fresh = stage(&owner, file);
    owner.commit(fresh).unwrap();
    assert!(matches!(owner.commit(stale),
        Err(LocalSourceError::StaleRevision { expected: SourceRevision(0), actual }) if actual == first));
    assert!(matches!(
        owner.snapshot(file, SourceRevision(0)),
        Err(LocalSourceError::StaleRevision { .. })
    ));

    edit(&mut owner, file, b"mine");
    let staged = stage(&owner, file);
    fs::write(&path, b"theirs").unwrap();
    assert!(matches!(
        owner.commit(staged),
        Err(LocalSourceError::ExternalChange(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), b"theirs");
    assert_eq!(owner.working(file).unwrap().bytes, b"mine");
    assert_eq!(owner.is_dirty(file), Some(true));
}

#[test]
fn one_failed_write_does_not_clear_its_own_edit_or_prevent_other_acknowledgements() {
    let (dir, failed_path, mut owner, failed) = file();
    let good_path = dir.path().join("site.css");
    fs::write(&good_path, b"p { color: red }").unwrap();
    let good = owner.open(&good_path).unwrap();
    edit(&mut owner, failed, b"failed candidate");
    let good_rev = edit(&mut owner, good, b"p { color: blue }");
    let failed_stage = stage(&owner, failed);
    let good_stage = stage(&owner, good);
    fs::remove_file(&failed_path).unwrap();
    fs::create_dir(&failed_path).unwrap();

    assert!(matches!(
        owner.commit(failed_stage),
        Err(LocalSourceError::Io(_))
    ));
    assert_eq!(
        owner.commit(good_stage).unwrap(),
        SaveAcknowledgement {
            file: good,
            revision: good_rev,
            wrote_file: true,
        }
    );
    assert_eq!(owner.durable_revision(failed), Some(SourceRevision(0)));
    assert_eq!(owner.working(failed).unwrap().bytes, b"failed candidate");
    assert_eq!(owner.is_dirty(failed), Some(true));
    assert_eq!(owner.is_dirty(good), Some(false));
    assert_eq!(fs::read(&good_path).unwrap(), b"p { color: blue }");
}

#[test]
fn unchanged_file_does_not_stage_or_change_its_last_modified_time() {
    let (dir, path, mut owner, file) = file();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let staged = stage(&owner, file);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    assert_eq!(
        owner.commit(staged).unwrap(),
        SaveAcknowledgement {
            file,
            revision: SourceRevision(0),
            wrote_file: false,
        }
    );
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), modified);
}
