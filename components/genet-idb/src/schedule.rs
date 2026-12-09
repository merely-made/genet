/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Connections and transactions for one database name in one storage key:
//! the connection queue ("open a database connection", "delete a
//! database"), versionchange and blocked delivery, upgrades, and when each
//! transaction may start.
//!
//! Deterministic and clockless. Callers feed it requests and
//! acknowledgements; it answers with [`Out`] events addressed to agents, and
//! the binding fires each as a task. Waiting ("wait for all of these events to
//! be fired", "wait until all connections are closed") is a state it stays
//! in until the matching acknowledgement or close arrives.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::backend::Backend;
use crate::database::{Database, Mode, Transaction};
use crate::error::Error;
use crate::schema::StoreId;

pub type AgentId = u64;
pub type ConnId = u64;
pub type ReqId = u64;
pub type TxnId = u64;

/// An open or delete request waiting in the connection queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Open {
        agent: AgentId,
        req: ReqId,
        version: Option<u64>,
    },
    Delete {
        agent: AgentId,
        req: ReqId,
    },
}

impl Ask {
    fn agent(self) -> AgentId {
        match self {
            Ask::Open { agent, .. } | Ask::Delete { agent, .. } => agent,
        }
    }

    fn req(self) -> ReqId {
        match self {
            Ask::Open { req, .. } | Ask::Delete { req, .. } => req,
        }
    }
}

/// What the binding must do, addressed to an agent.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Fire `versionchange` at a connection, then [`Schedule::ack_versionchange`].
    VersionChange {
        agent: AgentId,
        conn: ConnId,
        old: u64,
        new: Option<u64>,
    },
    /// Fire `blocked` at an open or delete request.
    Blocked {
        agent: AgentId,
        req: ReqId,
        old: u64,
        new: Option<u64>,
    },
    /// Fire `upgradeneeded` at an open request; its upgrade transaction runs.
    Upgrade {
        agent: AgentId,
        req: ReqId,
        conn: ConnId,
        txn: TxnId,
        old: u64,
        new: u64,
    },
    /// An open request succeeded with a connection.
    Opened {
        agent: AgentId,
        req: ReqId,
        conn: ConnId,
        version: u64,
    },
    /// A delete request succeeded; `old` is the deleted database's version.
    Deleted {
        agent: AgentId,
        req: ReqId,
        old: u64,
    },
    Failed {
        agent: AgentId,
        req: ReqId,
        error: Error,
    },
    /// A transaction may now process its requests.
    Started { agent: AgentId, txn: TxnId },
}

/// Opens, creates and deletes the backing store of one database name.
pub trait Provision {
    /// The stored database, or `None` if it does not exist.
    ///
    /// # Errors
    /// The backend could not be read.
    fn existing(&mut self) -> Result<Option<Box<dyn Backend>>, Error>;
    /// A new, empty backing store.
    ///
    /// # Errors
    /// The backend could not be created.
    fn create(&mut self) -> Result<Box<dyn Backend>, Error>;
    /// Remove the backing store.
    ///
    /// # Errors
    /// The backend could not be removed.
    fn delete(&mut self) -> Result<(), Error>;
}

struct Conn {
    agent: AgentId,
    close_pending: bool,
}

struct Txn {
    id: TxnId,
    conn: ConnId,
    agent: AgentId,
    mode: Mode,
    scope: BTreeSet<StoreId>,
    started: bool,
    state: Option<Transaction>,
}

enum Head {
    Idle,
    /// versionchange sent; waiting for these connections to acknowledge.
    Notifying {
        ask: Ask,
        waiting: BTreeSet<ConnId>,
        new: Option<u64>,
    },
    /// blocked sent (or not needed); waiting for the others to close.
    Closing {
        ask: Ask,
        new: Option<u64>,
    },
    Upgrading {
        ask: Ask,
        conn: ConnId,
        txn: TxnId,
    },
}

pub struct Schedule {
    name: Vec<u16>,
    db: Option<Database>,
    queue: VecDeque<Ask>,
    head: Head,
    conns: BTreeMap<ConnId, Conn>,
    txns: Vec<Txn>,
    next_id: u64,
}

impl Schedule {
    pub fn new(name: Vec<u16>) -> Self {
        Schedule {
            name,
            db: None,
            queue: VecDeque::new(),
            head: Head::Idle,
            conns: BTreeMap::new(),
            txns: Vec::new(),
            next_id: 0,
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn database(&self) -> Option<&Database> {
        self.db.as_ref()
    }

    /// Whether anything still holds this entry (for the service to drop it).
    pub fn is_idle(&self) -> bool {
        matches!(self.head, Head::Idle) && self.queue.is_empty() && self.conns.is_empty()
    }

    /// Queue an open or delete request.
    pub fn request(&mut self, ask: Ask, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        self.queue.push_back(ask);
        self.advance(provision, out);
    }

    fn load(&mut self, provision: &mut dyn Provision) -> Result<(), Error> {
        if self.db.is_none()
            && let Some(backend) = provision.existing()?
        {
            self.db = Some(Database::open(self.name.clone(), backend)?);
        }
        Ok(())
    }

    /// Process the queue head while it can make progress.
    fn advance(&mut self, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        loop {
            match &self.head {
                Head::Idle => {
                    let Some(ask) = self.queue.pop_front() else {
                        return;
                    };
                    if let Err(error) = self.load(provision) {
                        out.push(Out::Failed {
                            agent: ask.agent(),
                            req: ask.req(),
                            error,
                        });
                        continue;
                    }
                    self.begin(ask, provision, out);
                },
                Head::Closing { ask, new } => {
                    let (ask, new) = (*ask, *new);
                    if !self.others_closed(&ask) {
                        return;
                    }
                    self.head = Head::Idle;
                    self.finish(ask, new, provision, out);
                },
                Head::Notifying { .. } | Head::Upgrading { .. } => return,
            }
        }
    }

    /// The connections other than an upgrade's own, all closed.
    fn others_closed(&self, _ask: &Ask) -> bool {
        self.conns.is_empty()
    }

    fn begin(&mut self, ask: Ask, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        let current = self.db.as_ref().map(Database::version);
        let new = match ask {
            Ask::Delete { agent, req } if current.is_none() => {
                out.push(Out::Deleted { agent, req, old: 0 });
                return;
            },
            Ask::Delete { .. } => None,
            Ask::Open {
                agent,
                req,
                version,
            } => {
                let version = version.unwrap_or(current.unwrap_or(0).max(1));
                let old = current.unwrap_or(0);
                if old > version {
                    out.push(Out::Failed {
                        agent,
                        req,
                        error: Error::Version,
                    });
                    return;
                }
                if old == version {
                    let conn = self.id();
                    self.conns.insert(
                        conn,
                        Conn {
                            agent,
                            close_pending: false,
                        },
                    );
                    out.push(Out::Opened {
                        agent,
                        req,
                        conn,
                        version,
                    });
                    return;
                }
                Some(version)
            },
        };
        let old = current.unwrap_or(0);
        let waiting: BTreeSet<ConnId> = self
            .conns
            .iter()
            .filter(|(_, c)| !c.close_pending)
            .map(|(&id, _)| id)
            .collect();
        for &conn in &waiting {
            out.push(Out::VersionChange {
                agent: self.conns[&conn].agent,
                conn,
                old,
                new,
            });
        }
        self.head = Head::Notifying { ask, waiting, new };
        self.after_notify(provision, out);
    }

    /// The binding fired `versionchange` at `conn`.
    pub fn ack_versionchange(
        &mut self,
        conn: ConnId,
        provision: &mut dyn Provision,
        out: &mut Vec<Out>,
    ) {
        if let Head::Notifying { waiting, .. } = &mut self.head {
            waiting.remove(&conn);
        }
        self.after_notify(provision, out);
    }

    fn after_notify(&mut self, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        let Head::Notifying { ask, waiting, new } = &self.head else {
            return;
        };
        if !waiting.is_empty() {
            return;
        }
        let (ask, new) = (*ask, *new);
        if !self.conns.is_empty() {
            let old = self.db.as_ref().map_or(0, Database::version);
            out.push(Out::Blocked {
                agent: ask.agent(),
                req: ask.req(),
                old,
                new,
            });
        }
        self.head = Head::Closing { ask, new };
        self.advance(provision, out);
    }

    /// Every other connection has closed: delete, or run the upgrade.
    fn finish(
        &mut self,
        ask: Ask,
        new: Option<u64>,
        provision: &mut dyn Provision,
        out: &mut Vec<Out>,
    ) {
        let old = self.db.as_ref().map_or(0, Database::version);
        match (ask, new) {
            (Ask::Delete { agent, req }, _) => {
                self.db = None;
                match provision.delete() {
                    Ok(()) => out.push(Out::Deleted { agent, req, old }),
                    Err(error) => out.push(Out::Failed { agent, req, error }),
                }
            },
            (Ask::Open { agent, req, .. }, Some(new)) => {
                if self.db.is_none() {
                    match provision
                        .create()
                        .and_then(|backend| Database::open(self.name.clone(), backend))
                    {
                        Ok(db) => self.db = Some(db),
                        Err(error) => {
                            out.push(Out::Failed { agent, req, error });
                            return;
                        },
                    }
                }
                let conn = self.id();
                self.conns.insert(
                    conn,
                    Conn {
                        agent,
                        close_pending: false,
                    },
                );
                let txn = self.id();
                let state = self.db.as_ref().map(|db| db.begin_upgrade(new));
                let scope = state
                    .as_ref()
                    .map(|t| t.scope.iter().copied().collect())
                    .unwrap_or_default();
                self.txns.push(Txn {
                    id: txn,
                    conn,
                    agent,
                    mode: Mode::VersionChange,
                    scope,
                    started: true,
                    state,
                });
                self.head = Head::Upgrading { ask, conn, txn };
                out.push(Out::Upgrade {
                    agent,
                    req,
                    conn,
                    txn,
                    old,
                    new,
                });
            },
            (Ask::Open { agent, req, .. }, None) => out.push(Out::Failed {
                agent,
                req,
                error: Error::InvalidState,
            }),
        }
    }

    // ---- connections ----

    /// `close()` on a connection, or its agent going away.
    pub fn close(&mut self, conn: ConnId, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        if let Some(c) = self.conns.get_mut(&conn) {
            c.close_pending = true;
        }
        if let Head::Notifying { waiting, .. } = &mut self.head {
            waiting.remove(&conn);
        }
        self.reap(conn);
        self.after_notify(provision, out);
        self.advance(provision, out);
    }

    /// Drop a close-pending connection once its transactions have finished.
    fn reap(&mut self, conn: ConnId) {
        let pending = self.conns.get(&conn).is_some_and(|c| c.close_pending);
        if pending && !self.txns.iter().any(|t| t.conn == conn) {
            self.conns.remove(&conn);
        }
    }

    pub fn is_close_pending(&self, conn: ConnId) -> bool {
        self.conns.get(&conn).is_none_or(|c| c.close_pending)
    }

    // ---- transactions ----

    /// `IDBDatabase.transaction()`, after the binding's own checks.
    ///
    /// # Errors
    /// `InvalidState` for an unknown or closing connection, or no database.
    pub fn create_transaction(
        &mut self,
        conn: ConnId,
        mode: Mode,
        scope: Vec<StoreId>,
        out: &mut Vec<Out>,
    ) -> Result<TxnId, Error> {
        let agent = self
            .conns
            .get(&conn)
            .filter(|c| !c.close_pending)
            .ok_or(Error::InvalidState)?
            .agent;
        let state = Some(
            self.db
                .as_ref()
                .ok_or(Error::InvalidState)?
                .begin(mode, scope.clone()),
        );
        let id = self.id();
        self.txns.push(Txn {
            id,
            conn,
            agent,
            mode,
            scope: scope.into_iter().collect(),
            started: false,
            state,
        });
        self.start_ready(out);
        Ok(id)
    }

    fn start_ready(&mut self, out: &mut Vec<Out>) {
        for i in 0..self.txns.len() {
            if self.txns[i].started {
                continue;
            }
            let blocked = self.txns[..i].iter().any(|earlier| {
                !earlier.scope.is_disjoint(&self.txns[i].scope)
                    && (self.txns[i].mode != Mode::ReadOnly || earlier.mode != Mode::ReadOnly)
            });
            if !blocked {
                self.txns[i].started = true;
                out.push(Out::Started {
                    agent: self.txns[i].agent,
                    txn: self.txns[i].id,
                });
            }
        }
    }

    /// The database and a running transaction's state, for its requests.
    ///
    /// # Errors
    /// `InvalidState` for an unknown or unstarted transaction.
    pub fn transaction(&mut self, txn: TxnId) -> Result<(&Database, &mut Transaction), Error> {
        let db = self.db.as_ref().ok_or(Error::InvalidState)?;
        let t = self
            .txns
            .iter_mut()
            .find(|t| t.id == txn && t.started)
            .ok_or(Error::InvalidState)?;
        Ok((db, t.state.as_mut().ok_or(Error::InvalidState)?))
    }

    /// A transaction that may not have started, for checks that only read the
    /// schema it sees.
    ///
    /// # Errors
    /// `InvalidState` for an unknown transaction.
    pub fn peek(&self, txn: TxnId) -> Result<(&Database, &Transaction), Error> {
        let db = self.db.as_ref().ok_or(Error::InvalidState)?;
        let t = self
            .txns
            .iter()
            .find(|t| t.id == txn)
            .ok_or(Error::InvalidState)?;
        Ok((db, t.state.as_ref().ok_or(Error::InvalidState)?))
    }

    /// Commit or abort a transaction; later transactions may then start, a
    /// closing connection may close, and a finished upgrade answers its open
    /// request.
    ///
    /// # Errors
    /// `InvalidState` for an unknown transaction, or the backend's commit error.
    pub fn finish_transaction(
        &mut self,
        txn: TxnId,
        commit: bool,
        provision: &mut dyn Provision,
        out: &mut Vec<Out>,
    ) -> Result<(), Error> {
        let index = self
            .txns
            .iter()
            .position(|t| t.id == txn)
            .ok_or(Error::InvalidState)?;
        let record = self.txns.remove(index);
        let mut result = Ok(());
        if commit && let (Some(db), Some(state)) = (self.db.as_mut(), record.state) {
            result = db.commit(state);
        }
        let committed = commit && result.is_ok();
        if let Head::Upgrading {
            ask,
            conn,
            txn: upgrade,
        } = self.head
            && upgrade == txn
        {
            self.head = Head::Idle;
            let (agent, req) = (ask.agent(), ask.req());
            let closed = self.is_close_pending(conn);
            if committed && !closed {
                let version = self.db.as_ref().map_or(0, Database::version);
                out.push(Out::Opened {
                    agent,
                    req,
                    conn,
                    version,
                });
            } else {
                if !committed && self.db.as_ref().is_some_and(|db| db.version() == 0) {
                    // A first upgrade that aborts leaves no database behind.
                    self.db = None;
                    let _ = provision.delete();
                }
                if let Some(c) = self.conns.get_mut(&conn) {
                    c.close_pending = true;
                }
                out.push(Out::Failed {
                    agent,
                    req,
                    error: Error::Abort,
                });
            }
        }
        self.reap(record.conn);
        self.start_ready(out);
        self.advance(provision, out);
        result
    }
}

#[path = "schedule_agents.rs"]
mod agents;
pub use agents::Names;

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
