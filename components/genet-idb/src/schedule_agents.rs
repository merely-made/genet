/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! An agent going away (a worker terminated, a document unloaded): its
//! requests leave the queue, its transactions abort and its connections
//! close, so the agents left behind can proceed.

use super::{Head, Out, Provision, Schedule};
use crate::schedule::{AgentId, ConnId, TxnId};
use crate::schema::{IndexId, StoreId};

/// The handles one command names, as far as it names them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Names {
    pub conn: Option<ConnId>,
    pub txn: Option<TxnId>,
    pub store: Option<StoreId>,
    pub index: Option<IndexId>,
}

impl Schedule {
    /// Whether `agent` may use what a command names: its own connection and
    /// transaction, and only stores (and stores' indexes) in that
    /// transaction's scope. Ids are small integers, so a global must not reach
    /// another's by guessing. A connection or transaction that is already
    /// gone is left to the command itself (a late versionchange ack after
    /// `close()` is ordinary).
    pub fn permits(&self, agent: AgentId, names: Names) -> bool {
        if let Some(conn) = names.conn
            && self.conns.get(&conn).is_some_and(|c| c.agent != agent)
        {
            return false;
        }
        let Some(txn) = names.txn else {
            return names.store.is_none() && names.index.is_none();
        };
        let Some(t) = self.txns.iter().find(|t| t.id == txn) else {
            return true;
        };
        if t.agent != agent {
            return false;
        }
        let in_scope = |store: StoreId| match &t.state {
            Some(state) => state.scope.contains(&store),
            None => t.scope.contains(&store),
        };
        let index_store = names.index.map(|index| {
            let schema = match (&self.db, &t.state) {
                (Some(db), Some(state)) => Some(db.schema_for(state)),
                (Some(db), None) => Some(db.schema()),
                _ => None,
            };
            schema.and_then(|s| s.index(index).ok()).map(|i| i.store)
        });
        names.store.is_none_or(in_scope)
            && index_store.is_none_or(|store| store.is_some_and(in_scope))
    }

    /// Forget `agent`. Events for it may still be produced; the caller drops
    /// them.
    pub fn detach(&mut self, agent: AgentId, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        self.queue.retain(|ask| ask.agent() != agent);
        match self.head {
            // An abandoned request stops waiting; versionchange already sent
            // stays sent.
            Head::Notifying { ask, .. } | Head::Closing { ask, .. } if ask.agent() == agent => {
                self.head = Head::Idle;
            },
            _ => {},
        }
        // Aborting the upgrade transaction answers its open request and
        // clears the head.
        let txns: Vec<_> = self
            .txns
            .iter()
            .filter(|t| t.agent == agent)
            .map(|t| t.id)
            .collect();
        for txn in txns {
            let _ = self.finish_transaction(txn, false, provision, out);
        }
        let conns: Vec<_> = self
            .conns
            .iter()
            .filter(|(_, c)| c.agent == agent)
            .map(|(&id, _)| id)
            .collect();
        for conn in conns {
            self.close(conn, provision, out);
        }
        self.advance(provision, out);
    }
}
