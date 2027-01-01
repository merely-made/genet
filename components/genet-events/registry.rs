use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use genet_scripted_dom::NodeId;

use crate::path::PathItem;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TargetKey {
    Node(NodeId),
    Window(u64),
    Object(u64),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Owner(pub u32);

impl Owner {
    pub const SCRIPT: Owner = Owner(0);
    pub const AUTHORED: Owner = Owner(2);
}

#[derive(Clone, Debug)]
pub struct ListenerSpec {
    pub owner: Owner,
    pub token: u64,
    pub event_type: String,
    pub capture: bool,
    pub once: bool,
    pub passive: bool,
}

#[derive(Debug)]
pub struct Listener {
    pub id: u64,
    pub owner: Owner,
    pub token: u64,
    pub event_type: Rc<str>,
    pub capture: bool,
    pub once: bool,
    pub passive: bool,
    removed: Cell<bool>,
}

impl Listener {
    pub fn is_removed(&self) -> bool {
        self.removed.get()
    }
}

struct ActiveDispatch {
    path: Rc<Vec<PathItem>>,
    current: Option<TargetKey>,
}

#[derive(Default)]
pub struct Registry {
    lists: HashMap<TargetKey, Vec<Rc<Listener>>>,
    type_counts: HashMap<Rc<str>, usize>,
    next_listener: u64,
    next_dispatch: u64,
    active: HashMap<u64, ActiveDispatch>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, target: TargetKey, spec: ListenerSpec) -> Option<Rc<Listener>> {
        let list = self.lists.entry(target).or_default();
        let duplicate = list.iter().any(|l| {
            l.owner == spec.owner
                && l.token == spec.token
                && l.capture == spec.capture
                && *l.event_type == *spec.event_type
        });
        if duplicate {
            return None;
        }
        self.next_listener += 1;
        let event_type = self
            .type_counts
            .get_key_value(spec.event_type.as_str())
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| Rc::from(spec.event_type.as_str()));
        let listener = Rc::new(Listener {
            id: self.next_listener,
            owner: spec.owner,
            token: spec.token,
            event_type: event_type.clone(),
            capture: spec.capture,
            once: spec.once,
            passive: spec.passive,
            removed: Cell::new(false),
        });
        list.push(listener.clone());
        *self.type_counts.entry(event_type).or_default() += 1;
        Some(listener)
    }

    pub fn remove(
        &mut self,
        target: TargetKey,
        owner: Owner,
        token: u64,
        event_type: &str,
        capture: bool,
    ) -> bool {
        let Some(list) = self.lists.get(&target) else {
            return false;
        };
        let Some(found) = list.iter().find(|l| {
            l.owner == owner && l.token == token && l.capture == capture && *l.event_type == *event_type
        }) else {
            return false;
        };
        let found = found.clone();
        self.remove_listener(target, &found);
        true
    }

    pub fn remove_listener(&mut self, target: TargetKey, listener: &Rc<Listener>) {
        if listener.removed.replace(true) {
            return;
        }
        if let Some(list) = self.lists.get_mut(&target) {
            list.retain(|l| !Rc::ptr_eq(l, listener));
            if list.is_empty() {
                self.lists.remove(&target);
            }
        }
        self.uncount(&listener.event_type);
    }

    fn uncount(&mut self, event_type: &Rc<str>) {
        if let Some(n) = self.type_counts.get_mut(event_type) {
            *n -= 1;
            if *n == 0 {
                self.type_counts.remove(event_type);
            }
        }
    }

    pub fn token_in_use(&self, target: TargetKey, owner: Owner, token: u64) -> bool {
        self.lists
            .get(&target)
            .is_some_and(|list| list.iter().any(|l| l.owner == owner && l.token == token))
    }

    pub fn has_listeners(&self, target: TargetKey) -> bool {
        self.lists.contains_key(&target)
    }

    pub fn has_type(&self, event_type: &str) -> bool {
        self.type_counts.contains_key(event_type)
    }

    pub fn has_listener(&self, target: TargetKey, event_type: &str) -> bool {
        self.listeners(target, event_type, None).next().is_some()
    }

    pub(crate) fn listeners<'a>(
        &'a self,
        target: TargetKey,
        event_type: &'a str,
        fallback: Option<&'a str>,
    ) -> impl Iterator<Item = &'a Rc<Listener>> {
        let list = self.lists.get(&target).map(Vec::as_slice).unwrap_or_default();
        let name = match fallback {
            Some(legacy) if !list.iter().any(|l| *l.event_type == *event_type) => legacy,
            _ => event_type,
        };
        list.iter().filter(move |l| *l.event_type == *name)
    }

    pub fn snapshot(&self, target: TargetKey, event_type: &str) -> Vec<Rc<Listener>> {
        self.listeners(target, event_type, None).cloned().collect()
    }

    pub fn has_non_passive(&self, targets: &[TargetKey], event_type: &str) -> bool {
        let fallback = crate::trusted_fallback(event_type);
        targets.iter().any(|&target| {
            self.listeners(target, event_type, fallback).any(|l| !l.passive)
        })
    }

    pub fn any_listener_on(&self, target: TargetKey) -> bool {
        self.has_listeners(target)
    }

    pub fn drop_target(&mut self, target: TargetKey) -> Vec<(Owner, u64)> {
        let Some(list) = self.lists.remove(&target) else {
            return Vec::new();
        };
        let mut tokens = Vec::with_capacity(list.len());
        for l in list {
            l.removed.set(true);
            self.uncount(&l.event_type);
            tokens.push((l.owner, l.token));
        }
        tokens
    }

    pub fn drop_owner(&mut self, target: TargetKey, owner: Owner) {
        let Some(list) = self.lists.remove(&target) else {
            return;
        };
        let (dropped, kept): (Vec<_>, Vec<_>) =
            list.into_iter().partition(|listener| listener.owner == owner);
        for listener in dropped {
            listener.removed.set(true);
            self.uncount(&listener.event_type);
        }
        if !kept.is_empty() {
            self.lists.insert(target, kept);
        }
    }

    pub fn nodes_of(&self, owner: Owner) -> Vec<NodeId> {
        self.lists
            .iter()
            .filter(|(_, list)| list.iter().any(|listener| listener.owner == owner))
            .filter_map(|(target, _)| match target {
                TargetKey::Node(node) => Some(*node),
                _ => None,
            })
            .collect()
    }

    pub fn retain_nodes(&mut self, live: impl Fn(NodeId) -> bool) -> usize {
        let dead: Vec<TargetKey> = self
            .lists
            .keys()
            .filter(|k| matches!(k, TargetKey::Node(id) if !live(*id)))
            .copied()
            .collect();
        let n = dead.len();
        for key in dead {
            self.drop_target(key);
        }
        n
    }

    pub fn without_nodes(&self) -> Registry {
        let mut copy = Registry {
            next_listener: self.next_listener,
            next_dispatch: self.next_dispatch,
            ..Registry::default()
        };
        for (target, list) in &self.lists {
            if matches!(target, TargetKey::Node(_)) {
                continue;
            }
            for l in list {
                let fresh = Rc::new(Listener {
                    id: l.id,
                    owner: l.owner,
                    token: l.token,
                    event_type: l.event_type.clone(),
                    capture: l.capture,
                    once: l.once,
                    passive: l.passive,
                    removed: Cell::new(false),
                });
                *copy.type_counts.entry(fresh.event_type.clone()).or_default() += 1;
                copy.lists.entry(*target).or_default().push(fresh);
            }
        }
        copy
    }

    pub fn target_count(&self) -> usize {
        self.lists.len()
    }

    pub(crate) fn begin_dispatch(&mut self, path: Rc<Vec<PathItem>>) -> u64 {
        self.next_dispatch += 1;
        self.active.insert(
            self.next_dispatch,
            ActiveDispatch {
                path,
                current: None,
            },
        );
        self.next_dispatch
    }

    pub(crate) fn set_current(&mut self, dispatch: u64, current: Option<TargetKey>) {
        if let Some(active) = self.active.get_mut(&dispatch) {
            active.current = current;
        }
    }

    pub(crate) fn end_dispatch(&mut self, dispatch: u64) {
        self.active.remove(&dispatch);
    }

    pub fn composed_path(&self, dispatch: u64) -> Vec<TargetKey> {
        match self.active.get(&dispatch) {
            Some(ActiveDispatch {
                path,
                current: Some(current),
            }) => crate::path::composed_path(path, *current),
            _ => Vec::new(),
        }
    }
}
