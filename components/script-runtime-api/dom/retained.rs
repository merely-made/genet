use super::*;
use crate::{MAIN_REALM, RealmId, SharedHost};
use std::collections::BTreeMap;

pub(crate) struct RetiredStore {
    pub(crate) host: SharedHost,
    pub(crate) custody: RealmId,
}

pub(crate) type CustodyPlan = BTreeMap<RealmId, Option<RealmId>>;

fn custody_realm(
    state: &crate::AgentState,
    current: RealmId,
    retiring: &[RealmId],
    store: RealmId,
) -> Option<RealmId> {
    let top = state.frames.top_realm();
    let eligible = |realm: RealmId| {
        state.hosts.contains_key(&realm)
            && !retiring.contains(&realm)
            && (realm != MAIN_REALM || realm == top)
            && state.frames.same_origin(store, realm)
    };
    if eligible(current) {
        return Some(current);
    }
    if eligible(top) {
        return Some(top);
    }
    state.hosts.keys().copied().find(|&realm| eligible(realm))
}

pub(crate) fn plan(
    state: &crate::AgentState,
    current: RealmId,
    retiring: &[RealmId],
    retain: bool,
) -> CustodyPlan {
    let mut plan = CustodyPlan::new();
    for &realm in retiring.iter().filter(|realm| state.hosts.contains_key(realm)) {
        let custody = retain
            .then(|| custody_realm(state, current, retiring, realm))
            .flatten();
        plan.insert(realm, custody);
    }
    for (&realm, store) in &state.retired_hosts {
        if retiring.contains(&store.custody) {
            let custody = retain
                .then(|| custody_realm(state, current, retiring, realm))
                .flatten();
            plan.insert(realm, custody);
        }
    }
    plan
}

pub(crate) fn custody_moves(
    state: &crate::AgentState,
    retiring: &[RealmId],
    plan: &CustodyPlan,
    moves: &mut BTreeMap<(RealmId, RealmId), Vec<u64>>,
) {
    let kept = plan
        .iter()
        .filter_map(|(realm, custody)| Some((*realm, (*custody)?)))
        .filter_map(|(realm, custody)| {
            let host = state
                .hosts
                .get(&realm)
                .or_else(|| state.retired_hosts.get(&realm).map(|store| &store.host))?;
            Some((host, custody))
        });
    let untouched = state
        .retired_hosts
        .iter()
        .filter(|(realm, _)| !plan.contains_key(realm))
        .map(|(_, store)| (&store.host, store.custody));
    for (host, custody) in kept.chain(untouched) {
        for id in host.borrow().pins.iter() {
            let source = state
                .dom_adoption
                .custody_of(id.raw())
                .or_else(|| state.dom_adoption.creation_realm(id.origin_arena_id()));
            if let Some(source) = source.filter(|source| retiring.contains(source)) {
                moves.entry((source, custody)).or_default().push(id.raw());
            }
        }
    }
}

pub(crate) fn rehome(state: &mut crate::AgentState, plan: &CustodyPlan) {
    state.retired_hosts.retain(|realm, store| match plan.get(realm) {
        None => true,
        Some(Some(custody)) => {
            store.custody = *custody;
            true
        },
        Some(None) => false,
    });
}

pub(crate) fn retire(state: &mut crate::AgentState, realm: RealmId, plan: &CustodyPlan) {
    if let Some(host) = state.hosts.remove(&realm) {
        crate::webrtc::revoke(&host);
        if let Some(&Some(custody)) = plan.get(&realm) {
            state.retired_hosts.insert(realm, RetiredStore { host, custody });
        }
    }
}

pub(crate) fn all_stores(state: &crate::AgentState) -> BTreeMap<RealmId, SharedHost> {
    let mut stores = state.hosts.clone();
    stores.extend(state.retired_hosts.iter().map(|(&realm, store)| (realm, store.host.clone())));
    stores
}

pub(crate) fn is_retired(start: &SharedHost, realm: RealmId) -> bool {
    start
        .borrow()
        .agent
        .upgrade()
        .is_some_and(|agent| agent.borrow().retired_hosts.contains_key(&realm))
}

pub(crate) fn custody_for(state: &crate::AgentState, realm: RealmId) -> Option<RealmId> {
    state
        .retired_hosts
        .get(&realm)
        .map(|store| store.custody)
        .filter(|custody| state.hosts.contains_key(custody))
}

pub(crate) enum TreeClass {
    Rooted,
    Detached(NodeId),
}

pub(crate) fn classify(start: &SharedHost, id: NodeId) -> Option<TreeClass> {
    let (realm, owner) = adoption::owner_host(start, id)?;
    let retired = is_retired(start, realm);
    let mut host = owner.borrow_mut();
    let document = LayoutDom::document(&host.dom);
    let root = host.tree_root_of(id)?;
    Some(if root == document && !retired {
        TreeClass::Rooted
    } else {
        TreeClass::Detached(root)
    })
}

pub(crate) fn collect(agent: &std::rc::Rc<RefCell<crate::AgentState>>) -> usize {
    let stores: Vec<SharedHost> = agent
        .borrow()
        .retired_hosts
        .values()
        .map(|store| store.host.clone())
        .collect();
    let mut collected = 0;
    for shared in &stores {
        let mut host = shared.borrow_mut();
        let HostState { dom, pins, canvas, .. } = &mut *host;
        collected += dom.collect(pins.iter());
        canvas.retain_nodes(|node| dom.is_live(node));
    }
    agent
        .borrow_mut()
        .retired_hosts
        .retain(|_, store| store.host.borrow().pins.iter().next().is_some());
    collected
}
