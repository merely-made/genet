/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::*;
use crate::backend::MemoryBackend;

/// A memory database: nothing exists until the schedule creates it, and the
/// schedule keeps what it creates.
struct Memory;

impl Provision for Memory {
    fn existing(&mut self) -> Result<Option<Box<dyn Backend>>, Error> {
        Ok(None)
    }
    fn create(&mut self) -> Result<Box<dyn Backend>, Error> {
        Ok(Box::new(MemoryBackend::new()))
    }
    fn delete(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

fn schedule() -> Schedule {
    Schedule::new("db".encode_utf16().collect())
}

fn open(s: &mut Schedule, agent: AgentId, req: ReqId, version: Option<u64>) -> Vec<Out> {
    let mut out = Vec::new();
    s.request(
        Ask::Open {
            agent,
            req,
            version,
        },
        &mut Memory,
        &mut out,
    );
    out
}

/// Open and finish the upgrade (committing), returning the connection.
fn opened(s: &mut Schedule, agent: AgentId, req: ReqId, version: u64) -> ConnId {
    let out = open(s, agent, req, Some(version));
    let (conn, txn) = match out.as_slice() {
        [Out::Upgrade { conn, txn, .. }] => (*conn, *txn),
        [Out::Opened { conn, .. }] => return *conn,
        other => panic!("{other:?}"),
    };
    let mut out = Vec::new();
    s.finish_transaction(txn, true, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(
        out,
        vec![Out::Opened {
            agent,
            req,
            conn,
            version
        }]
    );
    conn
}

#[test]
fn first_open_upgrades_then_reopens_directly() {
    let mut s = schedule();
    let out = open(&mut s, 1, 10, None);
    assert!(
        matches!(out.as_slice(), [Out::Upgrade { old: 0, new: 1, .. }]),
        "{out:?}"
    );
    let Out::Upgrade { txn, conn, .. } = out[0] else {
        unreachable!()
    };
    let mut done = Vec::new();
    s.finish_transaction(txn, true, &mut Memory, &mut done)
        .unwrap();
    assert_eq!(
        done,
        vec![Out::Opened {
            agent: 1,
            req: 10,
            conn,
            version: 1
        }]
    );
    assert!(matches!(
        open(&mut s, 1, 11, None).as_slice(),
        [Out::Opened { version: 1, .. }]
    ));
    assert!(matches!(
        open(&mut s, 1, 12, Some(1)).as_slice(),
        [Out::Opened { version: 1, .. }]
    ));
}

#[test]
fn lower_version_fails() {
    let mut s = schedule();
    opened(&mut s, 1, 1, 3);
    assert_eq!(
        open(&mut s, 1, 2, Some(2)),
        vec![Out::Failed {
            agent: 1,
            req: 2,
            error: Error::Version
        }]
    );
}

#[test]
fn upgrade_waits_for_versionchange_then_blocked_then_close() {
    let mut s = schedule();
    let first = opened(&mut s, 1, 1, 1);
    let out = open(&mut s, 2, 2, Some(2));
    assert_eq!(
        out,
        vec![Out::VersionChange {
            agent: 1,
            conn: first,
            old: 1,
            new: Some(2)
        }]
    );
    let mut out = Vec::new();
    s.ack_versionchange(first, &mut Memory, &mut out);
    assert_eq!(
        out,
        vec![Out::Blocked {
            agent: 2,
            req: 2,
            old: 1,
            new: Some(2)
        }]
    );
    // A later request waits behind the blocked one.
    let mut queued = Vec::new();
    s.request(Ask::Delete { agent: 2, req: 3 }, &mut Memory, &mut queued);
    assert!(queued.is_empty());
    let mut out = Vec::new();
    s.close(first, &mut Memory, &mut out);
    let [
        Out::Upgrade {
            txn,
            conn,
            old: 1,
            new: 2,
            ..
        },
    ] = out.as_slice()
    else {
        panic!("{out:?}")
    };
    let (txn, conn) = (*txn, *conn);
    let mut out = Vec::new();
    s.finish_transaction(txn, true, &mut Memory, &mut out)
        .unwrap();
    // The upgrade's open succeeds; the queued delete then notifies its connection.
    assert_eq!(
        out,
        vec![
            Out::Opened {
                agent: 2,
                req: 2,
                conn,
                version: 2
            },
            Out::VersionChange {
                agent: 2,
                conn,
                old: 2,
                new: None
            },
        ]
    );
}

#[test]
fn closing_in_versionchange_avoids_blocked() {
    let mut s = schedule();
    let first = opened(&mut s, 1, 1, 1);
    let out = open(&mut s, 1, 2, Some(2));
    assert_eq!(out.len(), 1);
    let mut out = Vec::new();
    s.close(first, &mut Memory, &mut out);
    s.ack_versionchange(first, &mut Memory, &mut out);
    assert!(
        matches!(out.as_slice(), [Out::Upgrade { old: 1, new: 2, .. }]),
        "{out:?}"
    );
}

#[test]
fn delete_reports_old_version_and_missing_is_zero() {
    let mut s = schedule();
    let mut out = Vec::new();
    s.request(Ask::Delete { agent: 1, req: 1 }, &mut Memory, &mut out);
    assert_eq!(
        out,
        vec![Out::Deleted {
            agent: 1,
            req: 1,
            old: 0
        }]
    );
    let conn = opened(&mut s, 1, 2, 5);
    let mut out = Vec::new();
    s.close(conn, &mut Memory, &mut out);
    s.request(Ask::Delete { agent: 1, req: 3 }, &mut Memory, &mut out);
    assert_eq!(
        out,
        vec![Out::Deleted {
            agent: 1,
            req: 3,
            old: 5
        }]
    );
    assert!(s.database().is_none());
    assert!(s.is_idle());
}

#[test]
fn aborted_first_upgrade_leaves_nothing() {
    let mut s = schedule();
    let out = open(&mut s, 1, 1, Some(3));
    let [Out::Upgrade { txn, .. }] = out.as_slice() else {
        panic!()
    };
    let mut out = Vec::new();
    s.finish_transaction(*txn, false, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(
        out,
        vec![Out::Failed {
            agent: 1,
            req: 1,
            error: Error::Abort
        }]
    );
    assert!(matches!(
        open(&mut s, 1, 2, None).as_slice(),
        [Out::Upgrade { old: 0, new: 1, .. }]
    ));
}

#[test]
fn closing_during_upgrade_commits_but_fails_the_open() {
    let mut s = schedule();
    let out = open(&mut s, 1, 1, Some(1));
    let [Out::Upgrade { txn, conn, .. }] = out.as_slice() else {
        panic!()
    };
    let (txn, conn) = (*txn, *conn);
    let mut out = Vec::new();
    s.close(conn, &mut Memory, &mut out);
    s.finish_transaction(txn, true, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(
        out,
        vec![Out::Failed {
            agent: 1,
            req: 1,
            error: Error::Abort
        }]
    );
    assert_eq!(s.database().map(Database::version), Some(1));
}

#[test]
fn transaction_start_rules() {
    let mut s = schedule();
    let conn = opened(&mut s, 1, 1, 1);
    let mut out = Vec::new();
    let rw_a = s
        .create_transaction(conn, Mode::ReadWrite, vec![1], &mut out)
        .unwrap();
    let ro_b = s
        .create_transaction(conn, Mode::ReadOnly, vec![1], &mut out)
        .unwrap();
    let ro_c = s
        .create_transaction(conn, Mode::ReadOnly, vec![2], &mut out)
        .unwrap();
    let ro_d = s
        .create_transaction(conn, Mode::ReadOnly, vec![2, 3], &mut out)
        .unwrap();
    let rw_e = s
        .create_transaction(conn, Mode::ReadWrite, vec![3], &mut out)
        .unwrap();
    let ro_f = s
        .create_transaction(conn, Mode::ReadOnly, vec![3], &mut out)
        .unwrap();
    let started = |out: &[Out]| {
        out.iter()
            .map(|o| match o {
                Out::Started { txn, .. } => *txn,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    // Read-only transactions share; read-write waits for everything earlier
    // that overlaps; a reader waits behind an earlier overlapping writer.
    assert_eq!(started(&out), vec![rw_a, ro_c, ro_d]);
    let mut out = Vec::new();
    s.finish_transaction(rw_a, true, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(started(&out), vec![ro_b]);
    let mut out = Vec::new();
    s.finish_transaction(ro_d, true, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(started(&out), vec![rw_e]);
    let mut out = Vec::new();
    s.finish_transaction(rw_e, false, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(started(&out), vec![ro_f]);
    let _ = (ro_b, ro_c);
}

#[test]
fn close_waits_for_transactions() {
    let mut s = schedule();
    let conn = opened(&mut s, 1, 1, 1);
    let mut out = Vec::new();
    let txn = s
        .create_transaction(conn, Mode::ReadOnly, vec![1], &mut out)
        .unwrap();
    s.close(conn, &mut Memory, &mut out);
    assert!(s.is_close_pending(conn));
    assert_eq!(
        s.create_transaction(conn, Mode::ReadOnly, vec![1], &mut out),
        Err(Error::InvalidState)
    );
    let mut out = Vec::new();
    s.request(Ask::Delete { agent: 2, req: 2 }, &mut Memory, &mut out);
    // The closing connection gets no versionchange, but delete is blocked on it.
    assert_eq!(
        out,
        vec![Out::Blocked {
            agent: 2,
            req: 2,
            old: 1,
            new: None
        }]
    );
    let mut out = Vec::new();
    s.finish_transaction(txn, true, &mut Memory, &mut out)
        .unwrap();
    assert_eq!(
        out,
        vec![Out::Deleted {
            agent: 2,
            req: 2,
            old: 1
        }]
    );
}
