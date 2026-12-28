use std::fmt::Write;

use genet_scripted_dom::NodeId;
use script_engine_api::{RealmError, RealmId, ScriptEngine};

use super::aim::Spot;
use super::cross::Stream;
use super::track::{Pointer, PointerButton, PointerKind};
use crate::Runtime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EventClass {
    Pointer,
    /// A `PointerEvent` that tells of a whole click: it knows its pointer, but not how that
    /// touches the surface.
    Click,
    Mouse,
}

impl EventClass {
    fn name(self) -> &'static str {
        match self {
            Self::Pointer | Self::Click => "PointerEvent",
            Self::Mouse => "MouseEvent",
        }
    }
}

/// What an event says beside the state of its pointer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cause<'a> {
    /// The button that went down or up, or -1.
    pub(super) button: i16,
    /// How many presses followed each other.
    pub(super) detail: u32,
    pub(super) movement: (f64, f64),
    pub(super) passed: &'a [(f64, f64)],
}

impl Cause<'_> {
    pub(super) fn boundary(button: i16) -> Self {
        Self {
            button,
            detail: 0,
            movement: (0.0, 0.0),
            passed: &[],
        }
    }

    pub(super) fn button(button: PointerButton, detail: u32) -> Self {
        Self {
            detail,
            ..Self::boundary(button.number())
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Answer {
    pub(super) is_cancelled: bool,
    /// Where a link leads that the click of a host activated.
    pub(super) link: Option<String>,
}

pub(super) struct Sent {
    pub(super) aim: Vec<Spot>,
    pub(super) is_cancelled: bool,
}

fn values(pointer: &Pointer, class: EventClass, place: (f64, f64), cause: Cause<'_>) -> String {
    let held = pointer.modifiers;
    let keys = u8::from(held.ctrl)
        | u8::from(held.shift) << 1
        | u8::from(held.alt) << 2
        | u8::from(held.meta) << 3;
    let mut text = format!(
        "{},{},{},{},{},{},{},{},{},{keys}",
        place.0,
        place.1,
        pointer.place.0,
        pointer.place.1,
        cause.movement.0,
        cause.movement.1,
        cause.button,
        pointer.buttons,
        cause.detail,
    );
    if class == EventClass::Mouse {
        return text;
    }
    let is_live = class == EventClass::Pointer;
    let primary = u8::from(is_live && pointer.is_primary);
    let _ = write!(text, ",{},{},{primary}", pointer.id, pointer.kind as u8);
    if is_live {
        let contact = &pointer.contact;
        let pair = |value: Option<(f64, f64)>| {
            value.map_or_else(|| ",".to_owned(), |(one, other)| format!("{one},{other}"))
        };
        let pressure = match contact.pressure {
            _ if pointer.buttons == 0 => 0.0,
            Some(pressure) if pointer.kind != PointerKind::Mouse => pressure,
            _ => 0.5,
        };
        let _ = write!(
            text,
            ",{},{},{pressure},{},{},{},{}",
            contact.width,
            contact.height,
            contact.tangential_pressure,
            pair(contact.tilt),
            contact.twist,
            pair(contact.angles),
        );
    }
    text
}

impl<E: ScriptEngine> Runtime<E> {
    /// Sends one event to `spot`, unless its element left the page or nobody listens.
    pub(super) fn send(
        &mut self,
        id: u32,
        class: EventClass,
        kind: &'static str,
        spot: Spot,
        related: Option<NodeId>,
        cause: Cause<'_>,
    ) -> Result<Answer, E::Error> {
        if !self.holds_node(spot.realm, spot.node) || !self.is_heard(spot.realm, kind) {
            return Ok(Answer::default());
        }
        let related = related.filter(|&node| self.holds_node(spot.realm, node));
        let mut text = values(&self.pointer(id), class, spot.place, cause);
        if matches!(kind, "pointermove" | "pointerrawupdate") {
            self.write_steps(id, spot, cause, &mut text);
        }
        let hands_links_over = spot.realm == self.top_realm() || self.pointer(id).leaves_links;
        let source = if kind == "click" && hands_links_over {
            "host"
        } else {
            ""
        };
        self.fire(
            spot.realm,
            Some(spot.node),
            class,
            kind,
            related,
            &text,
            source,
        )
    }

    /// Sends a `mouseup` to the window, for a press that ends outside of every element.
    pub(super) fn send_to_window(&mut self, id: u32, realm: RealmId) -> Result<Answer, E::Error> {
        let place = self.pointer(id).place;
        let place = self.place_in(realm, place);
        let cause = Cause::boundary(0);
        let text = values(&self.pointer(id), EventClass::Mouse, place, cause);
        self.fire(realm, None, EventClass::Mouse, "mouseup", None, &text, "")
    }

    fn fire(
        &mut self,
        realm: RealmId,
        node: Option<NodeId>,
        class: EventClass,
        kind: &'static str,
        related: Option<NodeId>,
        values: &str,
        source: &str,
    ) -> Result<Answer, E::Error> {
        let raw =
            |node: Option<NodeId>| node.map_or_else(String::new, |node| node.raw().to_string());
        let args = [
            &raw(node),
            class.name(),
            kind,
            &raw(related),
            values,
            source,
        ];
        let answer = match self.call_event_task(realm, "__fireInput", &args) {
            Ok(answer) => self.task_text(&answer)?,
            Err(RealmError::NoSuchRealm(_) | RealmError::Refused(_)) => {
                return Ok(Answer::default());
            },
            Err(error) => return Err(self.engine_error(&error.to_string())),
        };
        self.perform_microtask_checkpoint();
        Ok(Answer {
            is_cancelled: answer == "false",
            link: answer.strip_prefix('@').map(str::to_owned),
        })
    }

    /// Whether anything in the page may listen to `kind`, or a click may have an effect.
    fn is_heard(&self, realm: RealmId, kind: &str) -> bool {
        let Ok(host) = self.host_in_realm(realm) else {
            return false;
        };
        let host = host.borrow();
        if kind == "pointerrawupdate" && !host.secure_context.0 {
            return false;
        }
        kind == "click"
            || host.dom.has_handler_attribute_changes()
            || self.agent.borrow().events.borrow().has_type(kind)
    }

    /// Adds the places that `getCoalescedEvents()` tells, the last one being that of the event.
    fn write_steps(&self, id: u32, spot: Spot, cause: Cause<'_>, text: &mut String) {
        let place = self.pointer(id).place;
        let mut before = (place.0 - cause.movement.0, place.1 - cause.movement.1);
        for on_screen in cause.passed.iter().copied().chain([place]) {
            let (x, y) = if on_screen == place {
                spot.place
            } else {
                self.place_in(spot.realm, on_screen)
            };
            let _ = write!(
                text,
                ";{x},{y},{},{},{},{}",
                on_screen.0,
                on_screen.1,
                on_screen.0 - before.0,
                on_screen.1 - before.1,
            );
            before = on_screen;
        }
    }

    /// Sends a pointer event to what the pointer is over, after the events that tell where the
    /// pointer went and who captured it.
    pub(super) fn fire_pointer(
        &mut self,
        id: u32,
        kind: &'static str,
        cause: Cause<'_>,
        pressed: Option<PointerButton>,
    ) -> Result<Sent, E::Error> {
        self.process_capture(id, cause.button)?;
        let aim = self.aim(id);
        let is_main = matches!(kind, "pointerdown" | "pointermove" | "pointerup");
        let streams = if is_main {
            self.pointer(id).streams()
        } else {
            &[Stream::Pointer]
        };
        self.cross(streams, id, &aim, cause.button)?;
        let Some(&spot) = aim
            .last()
            .filter(|spot| self.holds_node(spot.realm, spot.node))
        else {
            return Ok(Sent {
                aim,
                is_cancelled: false,
            });
        };
        if is_main {
            self.pointer(id).active = Some(spot.realm);
        }
        if let Some(button) = pressed {
            self.hold_press(id, button, spot);
            if kind == "pointerdown" && self.pointer(id).is_direct() {
                self.pointer(id).wants_capture = Some((spot.realm, spot.node));
            }
        }
        if matches!(kind, "pointerdown" | "pointerup") {
            self.press_layers(spot, kind)?;
        }
        let answer = self.send(id, EventClass::Pointer, kind, spot, None, cause)?;
        Ok(Sent {
            aim,
            is_cancelled: answer.is_cancelled,
        })
    }

    /// Closes the dialogs and popovers that a press or a release outside of them closes.
    fn press_layers(&mut self, spot: Spot, kind: &str) -> Result<(), E::Error> {
        if let Ok(host) = self.host_in_realm(spot.realm) {
            host.borrow_mut().pointer = Some((spot.place.0 as f32, spot.place.1 as f32));
        }
        self.private_form_host(spot.node.raw(), "pressLayers", kind)
            .map(drop)
    }

    /// Sends the mouse event that belongs to a pointer event which went to `aim`.
    pub(super) fn fire_mouse(
        &mut self,
        id: u32,
        kind: &'static str,
        aim: &[Spot],
        cause: Cause<'_>,
    ) -> Result<Answer, E::Error> {
        let spot = aim.last();
        match spot.and_then(|&spot| self.standing(Stream::Mouse.key(id), spot)) {
            Some(spot) => self.send(id, EventClass::Mouse, kind, spot, None, cause),
            None => Ok(Answer::default()),
        }
    }
}
