// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! DOM stores of discarded documents that script can still reach.
//!
//! HTML's "destroy a document" stops its scripts and tasks; it never deletes
//! nodes. A parent holding `iframe.contentDocument`, or any node of it, keeps
//! the whole tree working after the iframe is removed or navigated. The realm
//! goes, its store does not: the store moves here, and the canonical reflectors
//! of its pinned nodes move to a surviving *custody* realm, whose dead-reflector
//! drain and opaque-root policy then cover them. A retired store is freed by the
//! GC tick once its last pin retires.
//!
//! A retired document is never host-rooted: its connected nodes form one
//! detached component whose root is the document node.
use super::*;
use crate::{MAIN_REALM, RealmId, SharedHost};
use std::collections::BTreeMap;

pub(crate) struct RetiredStore {
    pub(crate) host: SharedHost,
    /// The live realm whose reflector cache holds this store's canonical
    /// reflectors, and which mints any new ones.
    pub(crate) custody: RealmId,
}

/// Which surviving realm takes custody of each store a teardown of
/// `retiring` touches: the retiring stores themselves (when `retain`), and the
/// stores retired earlier under a retiring custody realm. `None` drops the
/// store with its realm.
pub(crate) type CustodyPlan = BTreeMap<RealmId, Option<RealmId>>;

/// The custody realm for `store`'s document. It must be same-origin with that
/// document, since it builds wrappers for the document's nodes with its own
/// intrinsics, and one the opaque-root policy visits (the top realm or a
/// child), so the bootstrap realm qualifies only when it is the top realm.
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

/// The reflector moves `plan` needs, grouped by source realm: every pin of a
/// kept store whose canonical reflector sits in a retiring realm.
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

/// Apply `plan` to the stores retired earlier: re-point or drop them.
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

/// Unregister `realm`'s store after its realm was torn down, keeping it under
/// `custody` when one survives.
pub(crate) fn retire(state: &mut crate::AgentState, realm: RealmId, plan: &CustodyPlan) {
    if let Some(host) = state.hosts.remove(&realm) {
        crate::webrtc::revoke(&host);
        if let Some(&Some(custody)) = plan.get(&realm) {
            state.retired_hosts.insert(realm, RetiredStore { host, custody });
        }
    }
}

/// Every store, live then retired, for the passes that must reach a retained
/// document's mutation records and reaction candidates.
pub(crate) fn all_stores(state: &crate::AgentState) -> BTreeMap<RealmId, SharedHost> {
    let mut stores = state.hosts.clone();
    stores.extend(state.retired_hosts.iter().map(|(&realm, store)| (realm, store.host.clone())));
    stores
}

/// Whether `realm` names a retired store rather than a live document.
pub(crate) fn is_retired(start: &SharedHost, realm: RealmId) -> bool {
    start
        .borrow()
        .agent
        .upgrade()
        .is_some_and(|agent| agent.borrow().retired_hosts.contains_key(&realm))
}

/// The custody realm of a retired store, for minting a reflector the dead
/// creation realm can no longer hold.
pub(crate) fn custody_for(state: &crate::AgentState, realm: RealmId) -> Option<RealmId> {
    state
        .retired_hosts
        .get(&realm)
        .map(|store| store.custody)
        .filter(|custody| state.hosts.contains_key(custody))
}

/// The opaque-root class of a reflected node: rooted when it is connected to a
/// live document, otherwise the root of the tree that keeps it company.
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

/// The GC tick's half: sweep each retired store against its pins and free the
/// stores whose last pin has retired. Returns the nodes collected.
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
