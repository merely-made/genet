/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! An agent going away (a worker terminated, a document unloaded): its
//! requests leave the queue, its transactions abort and its connections
//! close, so the agents left behind can proceed.

use super::{Head, Out, Provision, Schedule};
use crate::schedule::AgentId;

impl Schedule {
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
