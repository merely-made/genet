//! What a pointing device does, told to the page: Pointer Events and the mouse events that go
//! with them, for the top document and the frames in it.

mod aim;
mod capture;
mod click;
mod cross;
mod fire;
mod track;

use std::cell::RefMut;

use genet_scripted_dom::NodeId;
use layout_dom_api::{LayoutDom, PagePointer};
use script_engine_api::ScriptEngine;

pub use self::aim::Spot as PointerSpot;
use self::aim::Spot;
use self::cross::Stream;
use self::fire::Cause;
use self::track::Pointer;
pub(crate) use self::track::Pointers;
pub use self::track::{
    PointerAction, PointerButton, PointerContact, PointerInput, PointerKind, PointerSettings,
};
use crate::{HostState, Runtime};

/// What is left to do for the host after the page saw an input.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointerOutcome {
    /// The innermost element that the input went to.
    pub target: Option<PointerSpot>,
    /// Whether the page cancelled a press or a move. After such a press the focus stays where it
    /// was and the host starts no selection of text, after such a move it extends none.
    pub is_refused: bool,
    /// Whether a button is still down.
    pub is_held: bool,
    pub click: Option<PointerClick>,
    pub menu: ContextMenu,
}

/// What an input means for the context menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextMenu {
    #[default]
    NotAsked,
    /// The host opens its menu now.
    Wanted,
    /// The page cancelled `contextmenu`.
    Refused,
}

/// A press and a release of one button that the page saw as a click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerClick {
    pub target: u64,
    pub button: PointerButton,
    pub is_cancelled: bool,
    /// Where the link leads that the click activated in the top document. Links in frames are
    /// followed by the runtime.
    pub link: Option<String>,
    /// The attribute as written, for hosts which resolve a navigation themselves.
    pub href: Option<String>,
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<capture::PointerCapture>("__pointerCapture", 3)?;
    engine.eval(include_str!("pointer_input.js"))?;
    Ok(())
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn set_pointer_settings(&mut self, settings: PointerSettings) {
        self.pointers(|pointers| pointers.settings = settings);
    }

    /// Tells the page what a pointing device did, with every event that follows from it.
    pub fn pointer_input(&mut self, input: &PointerInput) -> Result<PointerOutcome, E::Error> {
        let Some(id) = self.pointers(|pointers| pointers.note(input)) else {
            return Ok(PointerOutcome::default());
        };
        let outcome = match input.action {
            PointerAction::Move => self.move_pointer(id, &input.passed),
            PointerAction::Press(button) => self.press_pointer(id, button, input.clicks),
            PointerAction::Release(button) => self.release_pointer(id, button, input.was_drag),
            PointerAction::Cancel => self.cancel_pointer(id),
            PointerAction::Leave => self.leave_window(id),
        }?;
        let is_held = self.pointers(|pointers| {
            let pointer = pointers.get(id);
            pointer.is_some_and(|pointer| pointer.buttons != 0)
        });
        Ok(PointerOutcome { is_held, ..outcome })
    }

    /// Whether a pointer is over the page without a finger or a hand on it: it can come to be over
    /// something else when only the page moves.
    pub fn has_resting_pointer(&self) -> bool {
        self.pointers(|pointers| !pointers.resting().is_empty())
    }

    /// Place a stationary mouse over a newly displayed page without inventing a move.
    pub fn place_mouse(&mut self, place: (f64, f64)) -> Result<(), E::Error> {
        let input = PointerInput::mouse(PointerAction::Move, place, Default::default());
        if let Some(id) = self.pointers(|pointers| pointers.note(&input)) {
            self.pointer(id).moved_from = Some(place);
            self.settle_pointer(id, -1)?;
        }
        Ok(())
    }

    /// Tells the page about elements that came under a resting pointer because the layout changed
    /// or something scrolled.
    pub fn settle_pointers(&mut self) -> Result<(), E::Error> {
        for id in self.pointers(|pointers| pointers.resting()) {
            self.settle_pointer(id, -1)?;
        }
        Ok(())
    }

    fn pointers<T>(&self, act: impl FnOnce(&mut Pointers) -> T) -> T {
        act(&mut self.agent.borrow_mut().pointers)
    }

    fn pointer(&self, id: u32) -> RefMut<'_, Pointer> {
        RefMut::map(self.agent.borrow_mut(), |agent| {
            agent.pointers.get(id).expect("the pointer is known")
        })
    }

    fn move_pointer(&mut self, id: u32, passed: &[(f64, f64)]) -> Result<PointerOutcome, E::Error> {
        let (movement, is_still) = {
            let mut pointer = self.pointer(id);
            let place = pointer.place;
            let from = pointer.moved_from.replace(place).unwrap_or(place);
            ((place.0 - from.0, place.1 - from.1), pointer.is_still)
        };
        if is_still {
            let aim = self.settle_pointer(id, -1)?;
            return Ok(outcome(&aim));
        }
        let cause = Cause {
            movement,
            passed,
            ..Cause::boundary(-1)
        };
        let hears_all = {
            let agent = self.agent.borrow();
            let events = agent.events.borrow();
            events.has_type("pointerrawupdate")
        };
        if hears_all {
            self.fire_pointer(id, "pointerrawupdate", cause, None)?;
        }
        let sent = self.fire_pointer(id, "pointermove", cause, None)?;
        let mut outcome = outcome(&sent.aim);
        if self.pointer(id).sends_mouse() {
            let answer = self.fire_mouse(id, "mousemove", &sent.aim, cause)?;
            outcome.is_refused = answer.is_cancelled;
        }
        Ok(outcome)
    }

    /// Offer selection to the document before starting a drag outside a native control.
    pub fn start_selection(&mut self, spot: Spot) -> Result<bool, E::Error> {
        let Ok(host) = self.host_in_realm(spot.realm) else { return Ok(false) };
        {
            let host = host.borrow();
            if !host.dom.is_connected(spot.node) {
                return Ok(false);
            }
            if host.dom.element_name(spot.node).is_some_and(|name| {
                matches!(name.local.as_str(), "input" | "textarea" | "select" | "button")
            }) {
                return Ok(true);
            }
        }
        Ok(self.private_form_host(spot.node.raw(), "selectStart", "")?
            && self.holds_node(spot.realm, spot.node))
    }

    fn press_pointer(
        &mut self,
        id: u32,
        button: PointerButton,
        clicks: Option<u32>,
    ) -> Result<PointerOutcome, E::Error> {
        if self.pointer(id).holds(button) {
            return Ok(PointerOutcome::default());
        }
        let at_ms = self.clock_elapsed_ms();
        let count = self.pointers(|pointers| pointers.count_press(id, button, at_ms, clicks));
        let is_first = {
            let mut pointer = self.pointer(id);
            pointer.presses[button as usize] = count;
            !pointer.set_button(button, true)
        };
        let kind = if is_first { "pointerdown" } else { "pointermove" };
        let sent = self.fire_pointer(id, kind, Cause::button(button, 0), Some(button))?;
        let mut outcome = outcome(&sent.aim);
        outcome.is_refused = {
            let mut pointer = self.pointer(id);
            if is_first {
                pointer.holder = sent.aim.last().map(|spot| spot.realm);
                pointer.is_quiet = sent.is_cancelled;
            }
            pointer.is_quiet
        };
        if self.pointer(id).sends_mouse() {
            self.pointer(id).has_mouse_down = true;
            let cause = Cause::button(button, count);
            let answer = self.fire_mouse(id, "mousedown", &sent.aim, cause)?;
            outcome.is_refused = answer.is_cancelled;
            if !answer.is_cancelled {
                let spot = sent.aim.last();
                let spot = spot.and_then(|&spot| self.standing(Stream::Mouse.key(id), spot));
                if let Some(spot) = spot {
                    self.dispatch_pointer_focus(spot.node.raw())?;
                }
            }
        }
        if button == PointerButton::Secondary && !self.menu_comes_late() {
            outcome.menu = self.ask_for_menu(id, &sent.aim)?;
        }
        Ok(outcome)
    }

    fn release_pointer(
        &mut self,
        id: u32,
        button: PointerButton,
        was_drag: bool,
    ) -> Result<PointerOutcome, E::Error> {
        if !self.pointer(id).holds(button) {
            return Ok(PointerOutcome::default());
        }
        let (count, is_last) = {
            let mut pointer = self.pointer(id);
            let count = std::mem::take(&mut pointer.presses[button as usize]);
            (count, !pointer.set_button(button, false))
        };
        let kind = if is_last { "pointerup" } else { "pointermove" };
        let sent = self.fire_pointer(id, kind, Cause::button(button, 0), None)?;
        if self.pointer(id).sends_mouse() {
            let cause = Cause::button(button, count);
            self.fire_mouse(id, "mouseup", &sent.aim, cause)?;
        }
        let clicked = self.click_target(id, button, sent.aim.last().copied());
        let had_capture = self.pointer(id).captured.is_some();
        if is_last {
            self.pointer(id).wants_capture = None;
            self.process_capture(id, button.number())?;
        }
        let mut outcome = outcome(&sent.aim);
        if let Some(spot) = clicked {
            outcome.click = Some(self.click(id, button, count, spot, was_drag)?);
        }
        if button == PointerButton::Secondary && self.menu_comes_late() {
            outcome.menu = self.ask_for_menu(id, &sent.aim)?;
        }
        if is_last {
            self.pointer(id).forget_buttons();
        }
        if self.pointer(id).is_direct() {
            self.cross(&[Stream::Pointer], id, &[], button.number())?;
            self.pointers(|pointers| pointers.forget(id));
        } else if is_last && had_capture {
            self.settle_pointer(id, button.number())?;
        }
        Ok(outcome)
    }

    fn cancel_pointer(&mut self, id: u32) -> Result<PointerOutcome, E::Error> {
        let pressed_in = {
            let mut pointer = self.pointer(id);
            pointer.buttons = 0;
            pointer.holder.filter(|_| pointer.has_mouse_down)
        };
        let sent = self.fire_pointer(id, "pointercancel", Cause::boundary(0), None)?;
        self.forget_presses(id);
        self.pointer(id).wants_capture = None;
        self.process_capture(id, 0)?;
        self.cross(&[Stream::Pointer], id, &[], 0)?;
        if let Some(realm) = pressed_in {
            self.send_to_window(id, realm)?;
        }
        self.pointer(id).forget_buttons();
        self.note_absence(id);
        Ok(outcome(&sent.aim))
    }

    /// The pointer went out of the window. While a button is held, the page keeps it.
    fn leave_window(&mut self, id: u32) -> Result<PointerOutcome, E::Error> {
        if self.pointer(id).buttons == 0 {
            let streams = self.pointer(id).streams();
            self.cross(streams, id, &[], -1)?;
            self.note_absence(id);
        }
        Ok(PointerOutcome::default())
    }

    fn note_absence(&mut self, id: u32) {
        let is_mouse = {
            let mut pointer = self.pointer(id);
            pointer.is_inside = false;
            pointer.moved_from = None;
            pointer.kind == PointerKind::Mouse
        };
        if !is_mouse {
            self.pointers(|pointers| pointers.forget(id));
        }
    }

    fn settle_pointer(&mut self, id: u32, button: i16) -> Result<Vec<Spot>, E::Error> {
        self.give_up_lost_capture(id, button)?;
        let aim = self.aim(id);
        let streams = self.pointer(id).streams();
        self.cross(streams, id, &aim, button)?;
        Ok(aim)
    }
}

impl HostState {
    /// What the mouse is over in this document and what a primary button holds down, for
    /// `:hover` and `:active`.
    pub fn page_pointer(&self) -> PagePointer<NodeId> {
        let first = |belongs: fn(u64) -> bool| {
            let mut paths = self.dom.held_paths();
            let (_, path) = paths.find(|(key, _)| belongs(*key))?;
            path.nodes.first().copied()
        };
        let over = first(|key| key == Stream::Mouse.key(0));
        PagePointer::at(&self.dom, over, first(click::is_primary_press))
    }
}

fn outcome(aim: &[Spot]) -> PointerOutcome {
    PointerOutcome {
        target: aim.last().copied(),
        ..PointerOutcome::default()
    }
}
