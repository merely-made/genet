use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;

use super::aim::{Spot, path_from};
use super::fire::{Cause, EventClass};
use super::track::PointerButton;
use super::{ContextMenu, PointerClick};
use crate::Runtime;

/// Under which number a document keeps the element where a button went down.
fn press_key(id: u32, button: PointerButton) -> u64 {
    u64::from(id) << 8 | (2 + button as u64)
}

pub(super) fn is_primary_press(key: u64) -> bool {
    key & 0xff == press_key(0, PointerButton::Primary)
}

impl<E: ScriptEngine> Runtime<E> {
    /// Keeps in mind where a button went down, for the click that may follow.
    pub(super) fn hold_press(&mut self, id: u32, button: PointerButton, spot: Spot) {
        let Ok(host) = self.host_in_realm(spot.realm) else {
            return;
        };
        let dom = &mut host.borrow_mut().dom;
        let path = path_from(dom, spot.node);
        dom.hold_path(press_key(id, button), path);
    }

    /// No button that is down now leads to a click any more.
    pub(super) fn forget_presses(&mut self, id: u32) {
        let holder = self.pointer(id).holder;
        let Some(host) = holder.and_then(|realm| self.host_in_realm(realm).ok()) else {
            return;
        };
        let dom = &mut host.borrow_mut().dom;
        for button in PointerButton::ALL {
            dom.drop_path(press_key(id, button));
        }
    }

    /// The element that gets the click: the one that captured the pointer, or else the innermost
    /// one around both the press and the release. An element that left the page in between leaves
    /// no click behind.
    pub(super) fn click_target(
        &mut self,
        id: u32,
        button: PointerButton,
        released: Option<Spot>,
    ) -> Option<Spot> {
        let (holder, captured) = {
            let pointer = self.pointer(id);
            (pointer.holder, pointer.captured)
        };
        let host = self.host_in_realm(holder?).ok()?;
        let dom = &mut host.borrow_mut().dom;
        let pressed = dom.drop_path(press_key(id, button))?;
        let spot = released.filter(|spot| Some(spot.realm) == holder)?;
        if !dom.is_connected(spot.node) {
            return None;
        }
        if captured == Some((spot.realm, spot.node)) {
            return Some(spot);
        }
        let node = path_from(dom, spot.node)
            .into_iter()
            .find(|node| pressed.nodes.contains(node))
            .filter(|&node| !pressed.is_cut && node != dom.document())?;
        Some(Spot { node, ..spot })
    }

    /// Sends `click` or `auxclick`, and `dblclick` after the second of two clicks. After a drag
    /// the click follows no link.
    pub(super) fn click(
        &mut self,
        id: u32,
        button: PointerButton,
        count: u32,
        spot: Spot,
        was_drag: bool,
    ) -> Result<PointerClick, E::Error> {
        let is_primary = button == PointerButton::Primary;
        let kind = if is_primary { "click" } else { "auxclick" };
        let cause = Cause::button(button, count);
        self.pointer(id).leaves_links = was_drag;
        let mut answer = self.send(id, EventClass::Click, kind, spot, None, cause)?;
        if was_drag && answer.link.take().is_some() {
            self.take_link_asker();
        }
        let link = answer.link.as_deref().and_then(|href| {
            let base = self.host.borrow().document_base_url();
            let base = base.as_deref().and_then(|base| url::Url::parse(base).ok());
            url::Url::options()
                .base_url(base.as_ref())
                .parse(href)
                .ok()
                .map(String::from)
        });
        if is_primary && count == 2 && !self.pointer(id).is_quiet {
            self.send(id, EventClass::Mouse, "dblclick", spot, None, cause)?;
        }
        Ok(PointerClick {
            target: spot.node.raw(),
            button,
            is_cancelled: answer.is_cancelled,
            link,
            href: answer.link,
        })
    }

    pub(super) fn menu_comes_late(&self) -> bool {
        self.pointers(|pointers| pointers.settings.menu_after_release)
    }

    /// Sends `contextmenu`, with which the page can keep the host from opening its menu.
    pub(super) fn ask_for_menu(&mut self, id: u32, aim: &[Spot]) -> Result<ContextMenu, E::Error> {
        let Some(&spot) = aim.last() else {
            return Ok(ContextMenu::Wanted);
        };
        let cause = Cause::button(PointerButton::Secondary, 0);
        let answer = self.send(id, EventClass::Click, "contextmenu", spot, None, cause)?;
        Ok(if answer.is_cancelled {
            ContextMenu::Refused
        } else {
            ContextMenu::Wanted
        })
    }
}
