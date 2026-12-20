use super::{Head, Out, Provision, Schedule};
use crate::schedule::{AgentId, ConnId, TxnId};
use crate::schema::{IndexId, StoreId};

#[derive(Clone, Copy, Debug, Default)]
pub struct Names {
    pub conn: Option<ConnId>,
    pub txn: Option<TxnId>,
    pub store: Option<StoreId>,
    pub index: Option<IndexId>,
}

impl Schedule {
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

    pub fn detach(&mut self, agent: AgentId, provision: &mut dyn Provision, out: &mut Vec<Out>) {
        self.queue.retain(|ask| ask.agent() != agent);
        match self.head {
            Head::Notifying { ask, .. } | Head::Closing { ask, .. } if ask.agent() == agent => {
                self.head = Head::Idle;
            },
            _ => {},
        }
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
