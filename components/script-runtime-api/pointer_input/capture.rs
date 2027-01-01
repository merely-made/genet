use layout_dom_api::LayoutDom as _;
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use super::cross::Stream;
use super::fire::{Cause, EventClass};
use super::track::Holder;
use crate::dom::adoption;
use crate::{OwnerResolvedCx as _, Runtime};

pub(super) struct PointerCapture;

impl<E: ScriptEngine> NativeFn<E> for PointerCapture {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let element = cx.arg(0);
        let Some(node) = cx.owned_node(&element)? else {
            return cx.make_string("TypeError");
        };
        let (operation, id) = (cx.arg(1), cx.arg(2));
        let operation = cx.value_to_string(&operation)?;
        let id = cx.value_to_string(&id)?.parse().ok();
        let holder = (node.owner_realm(), node.id());
        let is_connected = node.with_dom(|dom| dom.is_connected(node.id()));
        let agent = adoption::current_host(cx).and_then(|host| host.borrow().agent.upgrade());
        let answer = agent.map_or("", |agent| {
            let pointers = &mut agent.borrow_mut().pointers;
            pointers.ask_capture(&operation, id, holder, is_connected)
        });
        cx.make_string(answer)
    }
}

impl<E: ScriptEngine> Runtime<E> {
    /// Carries out what the page asked for with `setPointerCapture()` and
    /// `releasePointerCapture()`.
    pub(super) fn process_capture(&mut self, id: u32, button: i16) -> Result<(), E::Error> {
        self.give_up_lost_capture(id, button)?;
        let (captured, wanted) = {
            let pointer = self.pointer(id);
            (pointer.captured, pointer.wants_capture)
        };
        if captured == wanted {
            return Ok(());
        }
        if let Some(holder) = captured {
            self.pointer(id).captured = None;
            self.tell_capture(id, "lostpointercapture", holder, button)?;
        }
        if let Some((realm, node)) = wanted {
            let place = {
                let mut pointer = self.pointer(id);
                pointer.captured = wanted;
                pointer.place
            };
            let spots = self.spots_to(realm, node, place);
            self.cross(&[Stream::Pointer], id, &spots, button)?;
            self.tell_capture(id, "gotpointercapture", (realm, node), button)?;
            self.give_up_lost_capture(id, button)?;
        }
        Ok(())
    }

    /// An element that left the page loses the pointer. Its document hears of it.
    pub(super) fn give_up_lost_capture(&mut self, id: u32, button: i16) -> Result<(), E::Error> {
        let (captured, wanted) = {
            let pointer = self.pointer(id);
            (pointer.captured, pointer.wants_capture)
        };
        if wanted.is_some_and(|(realm, node)| !self.holds_node(realm, node)) {
            self.pointer(id).wants_capture = None;
        }
        let Some((realm, node)) = captured.filter(|&(realm, node)| !self.holds_node(realm, node))
        else {
            return Ok(());
        };
        {
            let mut pointer = self.pointer(id);
            pointer.captured = None;
            pointer.wants_capture = pointer.wants_capture.filter(|&holder| holder != (realm, node));
        }
        let Ok(host) = self.host_in_realm(realm) else {
            return Ok(());
        };
        let document = host.borrow().dom.document();
        self.tell_capture(id, "lostpointercapture", (realm, document), button)
    }

    fn tell_capture(
        &mut self,
        id: u32,
        kind: &'static str,
        (realm, node): Holder,
        button: i16,
    ) -> Result<(), E::Error> {
        let place = self.pointer(id).place;
        let spot = super::Spot {
            realm,
            node,
            place: self.place_in(realm, place),
        };
        let cause = Cause::boundary(button);
        self.send(id, EventClass::Pointer, kind, spot, None, cause)?;
        Ok(())
    }
}
