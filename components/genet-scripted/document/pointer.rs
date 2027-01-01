//! Pointing devices over a document with scripts. The page hears of an input first. What it
//! leaves to the host happens after that: a selection of text, the way through a link, a menu.

use script_engine_api::{RealmId, ScriptEngine};
use script_runtime_api::{
    ContextMenu, FormKeyModifiers, PointerAction, PointerButton, PointerInput, PointerKind,
    PointerOutcome, PointerSettings, PointerSpot,
};

use super::{LiveryScriptedDocument, report_runtime_task_error};
use crate::{LiveryCssom, ScriptedClick};

/// What became of an input of a pointing device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptedPointer {
    /// Whether the input hit the page, or moves a selection of text.
    pub is_handled: bool,
    /// Whether the page forbade what the host does by itself: to open its context menu, from the
    /// press of the secondary button to its release, or to act on a click with the middle button.
    pub is_cancelled: bool,
    /// Whether the host opens its context menu now.
    pub wants_menu: bool,
    /// Whether a button is still down, so that the page gets all moves, also those outside of the
    /// window.
    pub is_held: bool,
    /// What a click with the primary button did.
    pub click: ScriptedClick,
}

#[derive(Default)]
pub(super) struct PointerWork {
    /// The newest move of each device that the page has not heard of yet.
    moves: Vec<PointerInput>,
    /// How each document was laid out and scrolled in the last frame.
    seen: Vec<(RealmId, (u64, (f32, f32)))>,
    /// Whether something may have come under a resting pointer since then.
    has_moved_elements: bool,
    /// Whether the page heard of an input since the last pump and may look different now.
    has_told_page: bool,
    /// The document in which the held primary button selects text.
    selecting: Option<RealmId>,
    /// The child document to check before the top document after release.
    selected_child: Option<RealmId>,
    refuses_menu: bool,
}

impl PointerWork {
    fn keep_move(&mut self, mut input: PointerInput) {
        let is_earlier =
            |other: &PointerInput| (other.kind, other.device) == (input.kind, input.device);
        if let Some(index) = self.moves.iter().position(is_earlier) {
            let earlier = self.moves.remove(index);
            let mut passed = earlier.passed;
            passed.push(earlier.place);
            passed.append(&mut input.passed);
            input.passed = passed;
        }
        self.moves.push(input);
    }

    pub(super) fn is_due(&self) -> bool {
        self.has_told_page || self.has_moved_elements || !self.moves.is_empty()
    }
}

impl<E: ScriptEngine> LiveryScriptedDocument<E> {
    pub fn set_pointer_settings(&mut self, settings: PointerSettings) {
        self.rt.set_pointer_settings(settings);
    }

    pub fn place_mouse(&mut self, place: (f64, f64)) {
        if let Err(error) = self.rt.place_mouse(place) {
            report_runtime_task_error(&mut self.rt, "place mouse", error);
        }
    }

    /// Tells the page what a pointing device did. A move waits for the next [`Self::pump`] or for
    /// the next input of another kind: the page hears of all moves in between with one event.
    pub fn pointer_input(&mut self, mut input: PointerInput) -> ScriptedPointer {
        let mut answer = ScriptedPointer {
            is_handled: false,
            is_cancelled: false,
            wants_menu: false,
            is_held: false,
            click: ScriptedClick::Miss,
        };
        if self.lifecycle.frozen {
            return answer;
        }
        if input.action == PointerAction::Move {
            answer.is_handled = self.pointers.selecting.is_some();
            self.pointers.keep_move(input);
            return answer;
        }
        self.send_kept_moves();
        let ends_selection = matches!(
            input.action,
            PointerAction::Release(PointerButton::Primary) | PointerAction::Cancel
        );
        let selecting = ends_selection
            .then(|| self.pointers.selecting.take())
            .flatten()
            .and_then(|realm| self.cssom_of(realm));
        input.was_drag = selecting
            .as_ref()
            .is_some_and(|cssom| cssom.text_selection().is_some());
        let outcome = self.tell_page(&input);
        self.pointers.has_told_page = true;
        answer.is_handled = outcome.target.is_some();
        answer.is_held = outcome.is_held;
        answer.wants_menu = outcome.menu == ContextMenu::Wanted;
        let is_refused = outcome.menu == ContextMenu::Refused;
        match input.action {
            PointerAction::Press(PointerButton::Primary) => {
                if let Some(spot) = outcome
                    .target
                    .filter(|_| !outcome.is_refused && input.kind != PointerKind::Touch)
                {
                    self.begin_selection(spot);
                }
            },
            PointerAction::Release(PointerButton::Primary) => {
                if let (Some(cssom), Some(spot)) = (selecting, outcome.target) {
                    cssom.finish_text_selection(spot.place.0 as f32, spot.place.1 as f32);
                }
                answer.click = match outcome
                    .click
                    .and_then(|click| Some((click.href?, click.link)))
                {
                    Some((href, resolved)) => {
                        let current = self.current_document_address();
                        let at_host = crate::resolve_href(&current, &href);
                        let link = resolved.filter(|url| *url != at_host).unwrap_or(href);
                        self.follow_link(link)
                    },
                    None if answer.is_handled => ScriptedClick::Handled,
                    None => ScriptedClick::Miss,
                };
            },
            PointerAction::Press(PointerButton::Secondary) => {
                self.pointers.refuses_menu = is_refused;
                answer.is_cancelled = is_refused;
            },
            PointerAction::Release(PointerButton::Secondary) => {
                answer.is_cancelled = std::mem::take(&mut self.pointers.refuses_menu) || is_refused;
            },
            PointerAction::Press(_) => answer.is_cancelled = outcome.is_refused,
            PointerAction::Release(_) => {
                answer.is_cancelled = outcome.click.is_some_and(|click| click.is_cancelled);
            },
            PointerAction::Cancel => {
                if let Some(cssom) = selecting {
                    cssom.cancel_text_selection();
                }
            },
            PointerAction::Move | PointerAction::Leave => {},
        }
        self.drain_validation_reports();
        self.flush_dom_capture();
        answer
    }

    /// Clicks as a mouse does that comes to a place, goes down there and up again.
    pub fn click_at_result(&mut self, x: f32, y: f32) -> ScriptedClick {
        let place = (f64::from(x), f64::from(y));
        let input = |action| PointerInput {
            clicks: Some(1),
            ..PointerInput::mouse(action, place, FormKeyModifiers::default())
        };
        self.pointer_input(input(PointerAction::Move));
        self.pointer_input(input(PointerAction::Press(PointerButton::Primary)));
        let release = PointerAction::Release(PointerButton::Primary);
        self.pointer_input(input(release)).click
    }

    pub fn click_at(&mut self, x: f32, y: f32) -> bool {
        self.click_at_result(x, y) != ScriptedClick::Miss
    }

    pub fn cancel_text_selection(&mut self) -> bool {
        self.pointers.selecting = None;
        let inner = self.pointers.selected_child.take();
        let inner = inner.and_then(|realm| self.cssom_of(realm));
        let had_inner = inner.is_some_and(|cssom| cssom.cancel_text_selection());
        self.cssom.cancel_text_selection() || had_inner
    }

    /// The text that was selected last with a pointer, in whatever document of the page.
    pub(super) fn text_under_selection(&self) -> Option<String> {
        let inner = self.pointers.selected_child;
        let inner = inner.and_then(|realm| self.cssom_of(realm)?.text_selection());
        let selection = inner.or_else(|| self.cssom.text_selection());
        selection.map(|selection| selection.text)
    }

    pub(super) fn send_pointer_work(&mut self) {
        self.pointers.has_told_page = false;
        self.send_kept_moves();
        if std::mem::take(&mut self.pointers.has_moved_elements) {
            if let Err(error) = self.rt.settle_pointers() {
                report_runtime_task_error(&mut self.rt, "pointer input", error);
            }
        }
    }

    /// Looks after a frame whether something may have come under a resting pointer.
    pub(super) fn note_arrangements(&mut self) {
        let mut arrangements = vec![(self.rt.top_realm(), self.cssom.arrangement())];
        for (realm, cssom) in self.child_cssoms.borrow().iter() {
            arrangements.push((*realm, cssom.arrangement()));
        }
        if self.pointers.seen != arrangements {
            self.pointers.seen = arrangements;
            self.pointers.has_moved_elements = self.rt.has_resting_pointer();
        }
    }

    fn send_kept_moves(&mut self) {
        for input in std::mem::take(&mut self.pointers.moves) {
            let outcome = self.tell_page(&input);
            let Some(spot) = outcome.target.filter(|_| !outcome.is_refused) else {
                continue;
            };
            let cssom = self.pointers.selecting.filter(|&realm| realm == spot.realm);
            if let Some(cssom) = cssom.and_then(|realm| self.cssom_of(realm)) {
                cssom.extend_text_selection(spot.place.0 as f32, spot.place.1 as f32);
            }
        }
    }

    fn tell_page(&mut self, input: &PointerInput) -> PointerOutcome {
        self.rt.pointer_input(input).unwrap_or_else(|error| {
            report_runtime_task_error(&mut self.rt, "pointer input", error);
            PointerOutcome::default()
        })
    }

    fn begin_selection(&mut self, spot: PointerSpot) {
        if !self.rt.start_selection(spot).unwrap_or(false) {
            return;
        }
        self.cancel_text_selection();
        let begins = self.cssom_of(spot.realm).is_some_and(|cssom| {
            cssom.begin_text_selection(spot.place.0 as f32, spot.place.1 as f32)
        });
        self.pointers.selecting = begins.then_some(spot.realm);
        self.pointers.selected_child = self
            .pointers
            .selecting
            .filter(|&id| id != self.rt.top_realm());
    }

    fn follow_link(&mut self, link: String) -> ScriptedClick {
        let Some(fragment) = link.strip_prefix('#') else {
            return ScriptedClick::Navigate(link);
        };
        self.scroll_to_fragment(fragment);
        ScriptedClick::Handled
    }

    pub(super) fn cssom_of(&self, realm: RealmId) -> Option<LiveryCssom> {
        if realm == self.rt.top_realm() {
            return Some((*self.cssom).clone());
        }
        self.child_cssoms.borrow().get(&realm).cloned()
    }
}
