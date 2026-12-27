use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, NodeKind, flat_parent};
use script_engine_api::{RealmId, ScriptEngine};

use crate::Runtime;

/// An element under a pointer, with the pointer's place in the viewport of its document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub realm: RealmId,
    pub node: NodeId,
    pub place: (f64, f64),
}

/// `node` and what holds it on the page, from the inside out: elements and the document.
pub(super) fn path_from(dom: &ScriptedDom, node: NodeId) -> Vec<NodeId> {
    let mut path = Vec::new();
    let mut next = Some(node);
    while let Some(node) = next {
        if dom.kind(node) != NodeKind::ShadowRoot {
            path.push(node);
        }
        next = flat_parent(dom, node);
    }
    path
}

impl<E: ScriptEngine> Runtime<E> {
    /// The elements that a pointer is over, one for each document from the top document inwards:
    /// a frame element stands for the document that it shows.
    pub(super) fn aim(&self, id: u32) -> Vec<Spot> {
        let (place, captured, holder) = {
            let pointer = self.pointer(id);
            (pointer.place, pointer.captured, pointer.holder)
        };
        if let Some((realm, node)) = captured {
            if self.holds_node(realm, node) {
                return self.spots_to(realm, node, place);
            }
        }
        if let Some(realm) = holder.filter(|&realm| self.host_in_realm(realm).is_ok()) {
            if let Some(node) = self.element_at(realm, self.place_in(realm, place)) {
                return self.spots_to(realm, node, place);
            }
        }
        self.aim_from_top(place)
    }

    pub(crate) fn aim_from_top(&self, place: (f64, f64)) -> Vec<Spot> {
        let mut spots = Vec::new();
        let (width, height) = self.host.borrow().viewport_size;
        if !(0.0..f64::from(width)).contains(&place.0)
            || !(0.0..f64::from(height)).contains(&place.1)
        {
            return spots;
        }
        let (mut realm, mut place) = (self.top_realm(), place);
        while let Some(node) = self.element_at(realm, place) {
            spots.push(Spot { realm, node, place });
            let Some(inner) = self.document_at(realm, node, place) else {
                break;
            };
            (realm, place) = inner;
        }
        spots
    }

    /// The innermost element of one document at `place`. The root element takes what lies beside
    /// everything else.
    fn element_at(&self, realm: RealmId, place: (f64, f64)) -> Option<NodeId> {
        let host = self.host_in_realm(realm).ok()?;
        let geometry = host.borrow().geometry.clone();
        let hit = geometry?.element_at(place.0 as f32, place.1 as f32);
        let host = host.borrow();
        let dom = &host.dom;
        hit.map(NodeId::from_raw)
            .filter(|&node| dom.is_connected(node))
            .or_else(|| {
                dom.dom_children(dom.document())
                    .find(|&node| dom.kind(node) == NodeKind::Element)
            })
    }

    /// The document that the frame element `node` shows at `place`.
    fn document_at(
        &self,
        realm: RealmId,
        node: NodeId,
        place: (f64, f64),
    ) -> Option<(RealmId, (f64, f64))> {
        let inner = self.agent.borrow().frames.shown_by(node)?;
        let host = self.host_in_realm(realm).ok()?;
        let geometry = host.borrow().geometry.clone()?;
        let (width, height) = geometry.content_box_size(node.raw())?;
        let [x, y] = geometry
            .point_places(node.raw(), place.0 as f32, place.1 as f32)?
            .in_content_box;
        let is_inside = (0.0..width).contains(&x) && (0.0..height).contains(&y);
        is_inside.then_some((inner, (f64::from(x), f64::from(y))))
    }

    pub(super) fn spots_to(&self, realm: RealmId, node: NodeId, place: (f64, f64)) -> Vec<Spot> {
        let mut place = place;
        let mut spots = Vec::new();
        for (outer, frame) in self.frames_around(realm) {
            spots.push(Spot {
                realm: outer,
                node: frame,
                place,
            });
            place = self.place_in_frame(outer, frame, place);
        }
        spots.push(Spot { realm, node, place });
        spots
    }

    /// Where a place of the top viewport lies in the viewport of another document.
    pub(super) fn place_in(&self, realm: RealmId, place: (f64, f64)) -> (f64, f64) {
        self.frames_around(realm)
            .into_iter()
            .fold(place, |place, (outer, frame)| {
                self.place_in_frame(outer, frame, place)
            })
    }

    fn frames_around(&self, realm: RealmId) -> Vec<(RealmId, NodeId)> {
        let mut frames = Vec::new();
        let mut inner = realm;
        while let Ok(host) = self.host_in_realm(inner) {
            let Some((outer, _, frame)) = host.borrow().embedding_element(inner) else {
                break;
            };
            frames.push((outer, frame));
            inner = outer;
        }
        frames.reverse();
        frames
    }

    fn place_in_frame(&self, outer: RealmId, frame: NodeId, place: (f64, f64)) -> (f64, f64) {
        let geometry = self
            .host_in_realm(outer)
            .ok()
            .and_then(|host| host.borrow().geometry.clone());
        geometry
            .and_then(|handler| handler.point_places(frame.raw(), place.0 as f32, place.1 as f32))
            .map_or(place, |places| {
                let [x, y] = places.in_content_box;
                (f64::from(x), f64::from(y))
            })
    }

    pub(super) fn holds_node(&self, realm: RealmId, node: NodeId) -> bool {
        self.host_in_realm(realm)
            .is_ok_and(|host| host.borrow().dom.is_connected(node))
    }

    /// The innermost element that is left of the path held under `key` in one document.
    fn first_held(&self, realm: RealmId, key: u64) -> Option<NodeId> {
        let host = self.host_in_realm(realm).ok()?;
        let host = host.borrow();
        host.dom
            .held_path(key)?
            .nodes
            .first()
            .copied()
            .filter(|&node| host.dom.is_connected(node))
    }

    /// `spot`, or the nearest element of the path under `key` that still stands when a listener
    /// took the one of `spot` out of the page.
    pub(super) fn standing(&self, key: u64, spot: Spot) -> Option<Spot> {
        if self.holds_node(spot.realm, spot.node) {
            return Some(spot);
        }
        let node = self.first_held(spot.realm, key)?;
        Some(Spot { node, ..spot })
    }
}
