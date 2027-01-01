use genet_scripted_dom::NodeId;
use script_engine_api::{RealmId, ScriptEngine};

use super::aim::{Spot, path_from};
use super::fire::{Cause, EventClass};
use crate::Runtime;

/// The two chains of boundary events: one for each pointer, and one for the single mouse of older
/// pages that every primary pointer moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stream {
    Pointer,
    Mouse,
}

struct Names {
    class: EventClass,
    out: &'static str,
    leave: &'static str,
    over: &'static str,
    enter: &'static str,
}

impl Stream {
    pub(super) const BOTH: &'static [Self] = &[Self::Pointer, Self::Mouse];

    pub(super) fn key(self, id: u32) -> u64 {
        match self {
            Self::Pointer => u64::from(id) << 8,
            Self::Mouse => 1,
        }
    }

    fn names(self) -> Names {
        match self {
            Self::Pointer => Names {
                class: EventClass::Pointer,
                out: "pointerout",
                leave: "pointerleave",
                over: "pointerover",
                enter: "pointerenter",
            },
            Self::Mouse => Names {
                class: EventClass::Mouse,
                out: "mouseout",
                leave: "mouseleave",
                over: "mouseover",
                enter: "mouseenter",
            },
        }
    }
}

/// The way of one stream from the documents it was over to others.
struct Way {
    stream: Stream,
    before: Vec<RealmId>,
    /// How many documents it stays over, from the top document inwards.
    shared: usize,
}

impl<E: ScriptEngine> Runtime<E> {
    /// Tells the page that a pointer went from the elements it was over to those of `aim`. Each
    /// document hears of all `streams` before the next one does. `button` is that of the event
    /// which made this known.
    pub(super) fn cross(
        &mut self,
        streams: &[Stream],
        id: u32,
        aim: &[Spot],
        button: i16,
    ) -> Result<(), E::Error> {
        let next: Vec<RealmId> = aim.iter().map(|spot| spot.realm).collect();
        let ways = self.pointers(|pointers| {
            let way = |&stream: &Stream| {
                let before = pointers.go_over(stream, id, next.clone());
                let stays = before.iter().zip(&next).take_while(|(old, new)| old == new);
                let shared = stays.count();
                Way {
                    stream,
                    before,
                    shared,
                }
            };
            streams.iter().map(way).collect::<Vec<_>>()
        });
        let deepest = ways.iter().map(|way| way.before.len()).max();
        for depth in (0..deepest.unwrap_or(0)).rev() {
            for way in ways.iter().filter(|way| way.shared <= depth) {
                if let Some(&realm) = way.before.get(depth) {
                    self.leave_document(way.stream, id, realm, button)?;
                }
            }
        }
        for (depth, &spot) in aim.iter().enumerate() {
            for way in ways.iter().filter(|way| way.shared <= depth + 1) {
                let standing = match way.stream {
                    Stream::Pointer => self.holds_node(spot.realm, spot.node).then_some(spot),
                    Stream::Mouse => self.standing(Stream::Pointer.key(id), spot),
                };
                let Some(spot) = standing else {
                    continue;
                };
                if way.shared == depth + 1 {
                    self.cross_within(way.stream, id, spot, button)?;
                } else {
                    self.enter_document(way.stream, id, spot, button)?;
                }
            }
        }
        Ok(())
    }

    fn leave_document(
        &mut self,
        stream: Stream,
        id: u32,
        realm: RealmId,
        button: i16,
    ) -> Result<(), E::Error> {
        let Ok(host) = self.host_in_realm(realm) else {
            return Ok(());
        };
        let Some(old) = host.borrow_mut().dom.drop_path(stream.key(id)) else {
            return Ok(());
        };
        let place = self.pointer(id).place;
        let place = self.place_in(realm, place);
        let at = |node| Spot { realm, node, place };
        let names = stream.names();
        let cause = Cause::boundary(button);
        if let (false, Some(&target)) = (old.is_cut, old.nodes.first()) {
            self.send(id, names.class, names.out, at(target), None, cause)?;
        }
        for &node in &old.nodes {
            self.send(id, names.class, names.leave, at(node), None, cause)?;
        }
        Ok(())
    }

    fn enter_document(
        &mut self,
        stream: Stream,
        id: u32,
        spot: Spot,
        button: i16,
    ) -> Result<(), E::Error> {
        let Ok(host) = self.host_in_realm(spot.realm) else {
            return Ok(());
        };
        let path = path_from(&host.borrow().dom, spot.node);
        host.borrow_mut()
            .dom
            .hold_path(stream.key(id), path.clone());
        let names = stream.names();
        let cause = Cause::boundary(button);
        self.send(id, names.class, names.over, spot, None, cause)?;
        for &node in path.iter().rev() {
            self.send(
                id,
                names.class,
                names.enter,
                Spot { node, ..spot },
                None,
                cause,
            )?;
        }
        Ok(())
    }

    fn cross_within(
        &mut self,
        stream: Stream,
        id: u32,
        spot: Spot,
        button: i16,
    ) -> Result<(), E::Error> {
        let Ok(host) = self.host_in_realm(spot.realm) else {
            return Ok(());
        };
        let key = stream.key(id);
        let (old, new) = {
            let dom = &mut host.borrow_mut().dom;
            let old = dom.held_path(key).cloned().unwrap_or_default();
            if !old.is_cut && old.nodes.first() == Some(&spot.node) {
                return Ok(());
            }
            let new = path_from(dom, spot.node);
            dom.hold_path(key, new.clone());
            (old, new)
        };
        let names = stream.names();
        let cause = Cause::boundary(button);
        let from: Option<NodeId> = old.nodes.first().copied();
        let to = Some(spot.node);
        let at = |node| Spot { node, ..spot };
        if let (false, Some(from)) = (old.is_cut, from) {
            self.send(id, names.class, names.out, at(from), to, cause)?;
        }
        for &node in old.nodes.iter().filter(|node| !new.contains(node)) {
            self.send(id, names.class, names.leave, at(node), to, cause)?;
        }
        self.send(id, names.class, names.over, spot, from, cause)?;
        for &node in new.iter().rev().filter(|node| !old.nodes.contains(node)) {
            self.send(id, names.class, names.enter, at(node), from, cause)?;
        }
        Ok(())
    }
}
