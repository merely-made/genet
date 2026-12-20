use super::*;

impl HostState {
    pub fn child_document_base_url(&self, container: NodeId) -> Option<String> {
        let agent = self.agent.upgrade()?;
        let child = {
            let agent = agent.borrow();
            let realm = agent.frames.records.iter().find_map(|(realm, record)| {
                if record.owner != container {
                    return None;
                }
                let parent = agent.hosts.get(&record.parent)?;
                (parent.borrow().dom.arena_id() == self.dom.arena_id()).then_some(*realm)
            })?;
            agent.hosts.get(&realm)?.clone()
        };
        let base = child.borrow().document_base_url();
        base
    }
}

impl HostState {
    pub fn embedding_element(&self, realm: RealmId) -> Option<(RealmId, SharedHost, NodeId)> {
        let agent = self.agent.upgrade()?;
        let agent = agent.borrow();
        let record = agent.frames.records.get(&realm)?;
        if agent.hosts.get(&realm)?.borrow().dom.arena_id() != self.dom.arena_id() {
            return None;
        }
        Some((
            record.parent,
            agent.hosts.get(&record.parent)?.clone(),
            record.owner,
        ))
    }
}
