use genet_scripted_dom::NodeId;
use script_engine_api::RealmId;

use super::cross::Stream;
use crate::FormKeyModifiers;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerKind {
    #[default]
    Mouse,
    Pen,
    Touch,
}

/// The buttons of a mouse. The tip of a pen and a finger count as the primary one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Middle,
    Secondary,
    Back,
    Forward,
}

impl PointerButton {
    pub(super) const ALL: [Self; 5] = [
        Self::Primary,
        Self::Middle,
        Self::Secondary,
        Self::Back,
        Self::Forward,
    ];

    pub(super) fn number(self) -> i16 {
        self as i16
    }

    pub(super) fn bit(self) -> u16 {
        [1, 4, 2, 8, 16][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerAction {
    Move,
    Press(PointerButton),
    Release(PointerButton),
    /// The system took the pointer away, for example to drag something out of the page.
    Cancel,
    /// The pointer left the window.
    Leave,
}

/// How a pen or a finger touches the surface. What a device can't tell stays `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerContact {
    pub width: f64,
    pub height: f64,
    /// From 0 to 1.
    pub pressure: Option<f64>,
    /// From -1 to 1.
    pub tangential_pressure: f64,
    /// The lean of a pen to the right and towards the user, in degrees.
    pub tilt: Option<(f64, f64)>,
    /// The height of a pen over the surface and its direction, in radians.
    pub angles: Option<(f64, f64)>,
    /// In degrees.
    pub twist: f64,
}

impl Default for PointerContact {
    fn default() -> Self {
        Self {
            width: 1.0,
            height: 1.0,
            pressure: None,
            tangential_pressure: 0.0,
            tilt: None,
            angles: None,
            twist: 0.0,
        }
    }
}

/// One thing that a pointing device did. Places are CSS pixels of the top document's viewport.
#[derive(Clone, Debug)]
pub struct PointerInput {
    /// Tells several fingers or pens apart. All mice share one pointer.
    pub device: u64,
    pub kind: PointerKind,
    pub action: PointerAction,
    pub place: (f64, f64),
    pub modifiers: FormKeyModifiers,
    pub contact: PointerContact,
    /// How many presses followed each other up to this one, from a system that counts them.
    /// Without it [`PointerSettings`] decide.
    pub clicks: Option<u32>,
    /// Where the pointer came by since the last input, for a host that sends several moves as one.
    pub passed: Vec<(f64, f64)>,
    /// Whether the host used the way since the press for something of its own, such as a
    /// selection of text. The page still hears of the click, but no link is followed.
    pub was_drag: bool,
}

impl PointerInput {
    pub fn mouse(action: PointerAction, place: (f64, f64), modifiers: FormKeyModifiers) -> Self {
        Self {
            device: 0,
            kind: PointerKind::Mouse,
            action,
            place,
            modifiers,
            contact: PointerContact::default(),
            clicks: None,
            passed: Vec::new(),
            was_drag: false,
        }
    }
}

/// What counts as a double click and when the context menu opens. Hosts set it from the system's
/// own settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSettings {
    pub double_click_ms: f64,
    /// How far two presses of a double click may lie apart, in CSS pixels.
    pub double_click_distance: f64,
    /// Whether the menu opens when the secondary button is released, as on Windows, instead of
    /// when it is pressed.
    pub menu_after_release: bool,
}

impl Default for PointerSettings {
    fn default() -> Self {
        Self {
            double_click_ms: 500.0,
            double_click_distance: 4.0,
            menu_after_release: cfg!(windows),
        }
    }
}

pub(super) type Holder = (RealmId, NodeId);

#[derive(Debug)]
pub(super) struct Pointer {
    pub(super) id: u32,
    pub(super) kind: PointerKind,
    device: u64,
    pub(super) is_primary: bool,
    pub(super) is_inside: bool,
    pub(super) place: (f64, f64),
    pub(super) moved_from: Option<(f64, f64)>,
    /// Whether the last input changed neither the place nor the touch.
    pub(super) is_still: bool,
    pub(super) modifiers: FormKeyModifiers,
    pub(super) contact: PointerContact,
    pub(super) buttons: u16,
    /// The documents that have the pointer over them, from the top document inwards.
    over: Vec<RealmId>,
    /// The document that got the last press, move or release.
    pub(super) active: Option<RealmId>,
    /// The document where the first button went down gets everything until the last one goes up.
    pub(super) holder: Option<RealmId>,
    pub(super) captured: Option<Holder>,
    pub(super) wants_capture: Option<Holder>,
    /// The page cancelled `pointerdown`: no mouse events until the pointer is released.
    pub(super) is_quiet: bool,
    pub(super) has_mouse_down: bool,
    /// The running click comes after a drag and follows no link.
    pub(super) leaves_links: bool,
    /// The count of the running press of each button, 0 for a button that isn't pressed.
    pub(super) presses: [u32; 5],
}

impl Pointer {
    /// Whether this pointer moves the one mouse that older pages know.
    pub(super) fn leads_mouse(&self) -> bool {
        self.is_primary
    }

    pub(super) fn streams(&self) -> &'static [Stream] {
        if self.leads_mouse() {
            Stream::BOTH
        } else {
            &[Stream::Pointer]
        }
    }

    pub(super) fn is_direct(&self) -> bool {
        self.kind == PointerKind::Touch
    }

    /// Whether presses, moves and releases also reach the page as mouse events, right after the
    /// event of the pointer.
    pub(super) fn sends_mouse(&self) -> bool {
        self.leads_mouse() && !self.is_direct() && !self.is_quiet
    }

    /// Notes a button that went down or up. Answers whether any other button is held.
    pub(super) fn set_button(&mut self, button: PointerButton, is_down: bool) -> bool {
        let others = self.buttons & !button.bit();
        self.buttons = others | if is_down { button.bit() } else { 0 };
        others != 0
    }

    pub(super) fn holds(&self, button: PointerButton) -> bool {
        self.buttons & button.bit() != 0
    }

    pub(super) fn forget_buttons(&mut self) {
        self.buttons = 0;
        self.holder = None;
        self.is_quiet = false;
        self.has_mouse_down = false;
        self.presses = [0; 5];
    }
}

#[derive(Clone, Copy, Debug)]
struct LastPress {
    button: PointerButton,
    kind: PointerKind,
    place: (f64, f64),
    at_ms: f64,
    count: u32,
}

#[derive(Debug, Default)]
pub(crate) struct Pointers {
    pub(super) settings: PointerSettings,
    known: Vec<Pointer>,
    last_id: u32,
    last_press: Option<LastPress>,
    /// The documents that have the one old-style mouse over them, whatever device moves it.
    mouse_over: Vec<RealmId>,
}

impl Pointers {
    pub(super) const MOUSE: u32 = 1;

    /// Finds or makes the pointer of `input` and notes where it is. A finger exists only between
    /// its press and its release.
    pub(super) fn note(&mut self, input: &PointerInput) -> Option<u32> {
        let is_known = |pointer: &Pointer| {
            pointer.kind == input.kind
                && (input.kind == PointerKind::Mouse || pointer.device == input.device)
        };
        let index = match self.known.iter().position(is_known) {
            Some(index) => index,
            None => {
                let starts = match input.action {
                    PointerAction::Press(_) => true,
                    PointerAction::Move => input.kind != PointerKind::Touch,
                    _ => false,
                };
                if !starts {
                    return None;
                }
                self.known.push(self.fresh(input));
                self.last_id = self.last_id.max(Self::MOUSE);
                if input.kind != PointerKind::Mouse {
                    self.last_id += 1;
                }
                self.known.len() - 1
            },
        };
        let pointer = &mut self.known[index];
        if !matches!(input.action, PointerAction::Leave | PointerAction::Cancel) {
            pointer.is_still = pointer.moved_from == Some(input.place)
                && pointer.contact == input.contact
                && input.passed.iter().all(|place| *place == input.place);
            pointer.place = input.place;
            pointer.contact = input.contact;
            pointer.is_inside = true;
        }
        pointer.modifiers = input.modifiers;
        Some(pointer.id)
    }

    fn fresh(&self, input: &PointerInput) -> Pointer {
        Pointer {
            id: if input.kind == PointerKind::Mouse {
                Self::MOUSE
            } else {
                self.last_id.max(Self::MOUSE) + 1
            },
            kind: input.kind,
            device: input.device,
            is_primary: self.known.iter().all(|other| other.kind != input.kind),
            is_inside: true,
            place: input.place,
            moved_from: None,
            is_still: false,
            modifiers: input.modifiers,
            contact: input.contact,
            buttons: 0,
            over: Vec::new(),
            active: None,
            holder: None,
            captured: None,
            wants_capture: None,
            is_quiet: false,
            has_mouse_down: false,
            leaves_links: false,
            presses: [0; 5],
        }
    }

    pub(super) fn get(&mut self, id: u32) -> Option<&mut Pointer> {
        self.known.iter_mut().find(|pointer| pointer.id == id)
    }

    /// Notes which documents `stream` is over now. Answers those it was over.
    pub(super) fn go_over(&mut self, stream: Stream, id: u32, next: Vec<RealmId>) -> Vec<RealmId> {
        let over = match stream {
            Stream::Mouse => Some(&mut self.mouse_over),
            Stream::Pointer => self.get(id).map(|pointer| &mut pointer.over),
        };
        over.map(|over| std::mem::replace(over, next))
            .unwrap_or_default()
    }

    pub(super) fn forget(&mut self, id: u32) {
        self.known.retain(|pointer| pointer.id != id);
    }

    /// The pointers that rest over the page without a finger or a hand on them.
    pub(super) fn resting(&self) -> Vec<u32> {
        self.known
            .iter()
            .filter(|pointer| pointer.is_inside && pointer.kind != PointerKind::Touch)
            .map(|pointer| pointer.id)
            .collect()
    }

    /// Counts the presses that follow each other at one place, unless the system `counted` them.
    pub(super) fn count_press(
        &mut self,
        id: u32,
        button: PointerButton,
        at_ms: f64,
        counted: Option<u32>,
    ) -> u32 {
        let settings = self.settings;
        let Some((kind, place)) = self.get(id).map(|pointer| (pointer.kind, pointer.place)) else {
            return 1;
        };
        let follows = |last: &LastPress| {
            last.button == button
                && last.kind == kind
                && at_ms - last.at_ms <= settings.double_click_ms
                && (last.place.0 - place.0).abs() <= settings.double_click_distance
                && (last.place.1 - place.1).abs() <= settings.double_click_distance
        };
        let count = counted.unwrap_or_else(|| {
            let last = self.last_press.filter(follows);
            last.map_or(1, |last| last.count + 1)
        });
        self.last_press = Some(LastPress {
            button,
            kind,
            place,
            at_ms,
            count,
        });
        count
    }

    /// Answers `setPointerCapture()` and its two sisters: the name of an exception, or what
    /// `hasPointerCapture()` returns.
    pub(super) fn ask_capture(
        &mut self,
        operation: &str,
        id: Option<u32>,
        element: Holder,
        is_connected: bool,
    ) -> &'static str {
        let pointer = id.and_then(|id| self.get(id));
        let has_it = pointer
            .as_ref()
            .is_some_and(|pointer| pointer.wants_capture == Some(element));
        if operation == "hasPointerCapture" {
            return if has_it { "true" } else { "false" };
        }
        let Some(pointer) = pointer else {
            return "NotFoundError";
        };
        if operation == "releasePointerCapture" {
            if has_it {
                pointer.wants_capture = None;
            }
            return "";
        }
        if !is_connected {
            return "InvalidStateError";
        }
        if pointer.buttons != 0 && pointer.active == Some(element.0) {
            pointer.wants_capture = Some(element);
        }
        ""
    }
}
