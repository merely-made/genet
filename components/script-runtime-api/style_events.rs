use std::cell::RefCell;
use std::rc::Rc;

use genet_events::TargetKey;
use genet_scripted_dom::ChangedSheet;
use layout_dom_api::{LayoutDom, is_style};
use script_engine_api::{RealmId, ScriptEngine};

use crate::checkpoint::no_script_is_running;
use crate::dom::StyleSheetOutcome;
use crate::modules::{Loader, Page, STEP_AS_TASK, Step};
use crate::{AgentState, NodeId, SharedHost, document_load, frames};

/// The style and link elements that wait for the event that tells how it went with their sheet.
#[derive(Default)]
pub(crate) struct StyleEvents {
    due: Vec<Due>,
    is_queued: bool,
}

#[derive(Clone, Copy)]
struct Due {
    owner: NodeId,
    /// How often its sheet changed. Each change has its event, and only the last sheet can still be
    /// asked how it went: for the others there was nothing to wait for.
    changes: u32,
    from_parser: bool,
}

/// An element with somebody who hears its events, and how it went with its last sheet.
struct Heard {
    due: Due,
    outcome: StyleSheetOutcome,
}

impl StyleEvents {
    pub(crate) fn is_empty(&self) -> bool {
        self.due.is_empty()
    }

    /// The elements whose events are due. They stay until then, also outside of the document.
    pub(crate) fn waiting(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.due.iter().map(|due| due.owner)
    }

    /// Hands over the elements that move to another document.
    pub(crate) fn hand_over(&mut self, moving: &[NodeId], destination: &mut Self) {
        let moved = |due: &mut Due| moving.contains(&due.owner);
        destination.due.extend(self.due.extract_if(.., moved));
    }
}

/// Plans the events of the elements whose sheets have changed.
pub(crate) fn collect(
    agent: &Rc<RefCell<AgentState>>,
    realm: RealmId,
    host: &SharedHost,
    from_parser: bool,
) {
    {
        let host = &mut *host.borrow_mut();
        if !host.dom.has_changed_style_owners() {
            return;
        }
        let changed = host.dom.take_changed_style_owners();
        if host.stylesheets.is_none() {
            return;
        }
        let events = &mut host.style_events;
        for ChangedSheet { owner, changes } in changed {
            let known = events.due.iter().position(|due| due.owner == owner);
            let before = known.map_or(0, |place| events.due.remove(place).changes);
            let is_style = is_style(&host.dom, owner);
            events.due.push(Due {
                owner,
                changes: if is_style { before + changes } else { changes },
                from_parser,
            });
        }
    }
    queue(agent, realm, host);
}

/// Plans the task that sends what is due.
pub(crate) fn queue(agent: &Rc<RefCell<AgentState>>, realm: RealmId, host: &SharedHost) {
    {
        let events = &mut host.borrow_mut().style_events;
        if events.is_empty() || std::mem::replace(&mut events.is_queued, true) {
            return;
        }
    }
    let page = Page {
        agent: agent.clone(),
        host: host.clone(),
        realm,
    };
    page.queue(Step::StyleEvents, STEP_AS_TASK);
}

/// Sends the events that are due. An element that nobody listens to gets none, and its sheet isn't
/// loaded before the page needs it.
pub(crate) fn send<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>) {
    let due = {
        let events = &mut loader.page.host.borrow_mut().style_events;
        events.is_queued = false;
        std::mem::take(&mut events.due)
    };
    let (heard, _) = heard(&loader.page, due);
    tell(loader, &heard);
}

/// Lets a script that the parser has found wait for the sheets of the elements before it. Their
/// events come first, together with those of elements that had nothing to load.
pub(crate) fn send_before_script<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>) {
    let page = loader.page.clone();
    if page.host.borrow().style_events.is_empty() || !no_script_is_running(&page.agent) {
        return;
    }
    let due = std::mem::take(&mut page.host.borrow_mut().style_events.due);
    let (heard, unheard) = heard(&page, due);
    let was_waited_for = |heard: &Heard| heard.due.from_parser && heard.outcome.was_asked_for;
    let is_held = heard.iter().any(was_waited_for);
    let (now, later): (Vec<_>, Vec<_>) = heard
        .into_iter()
        .partition(|heard| is_held && (heard.due.from_parser || !heard.outcome.was_asked_for));
    let later = later.into_iter().map(|heard| heard.due);
    page.host.borrow_mut().style_events.due = unheard.into_iter().chain(later).collect();
    tell(loader, &now);
}

/// At the last load barrier, a parser sheet with no listener needs neither a task nor a fetch.
pub(crate) fn delays_load(page: &Page) -> bool {
    {
        let host = page.host.borrow();
        if host.style_events.is_empty() {
            return false;
        }
        if host
            .style_events
            .due
            .iter()
            .any(|due| !due.from_parser || observed(page, due))
        {
            return true;
        }
    }
    page.host.borrow_mut().style_events.due.clear();
    false
}

fn observed(page: &Page, due: &Due) -> bool {
    hears(page, due.owner, "load") || hears(page, due.owner, "error")
}

/// Parts off the elements that nobody listens to and asks the host how it went with the others,
/// which loads what isn't there yet.
fn heard(page: &Page, due: Vec<Due>) -> (Vec<Heard>, Vec<Due>) {
    let (heard, unheard): (Vec<_>, Vec<_>) = due.into_iter().partition(|due| observed(page, due));
    let handler = page.host.borrow().stylesheets.clone();
    let outcome = |due: Due| {
        let outcome = handler.as_ref()?.outcome(due.owner.raw());
        let is_style = is_style(&page.host.borrow().dom, due.owner);
        let gone = StyleSheetOutcome {
            is_loaded: true,
            was_asked_for: false,
        };
        let outcome = outcome.or(is_style.then_some(gone))?;
        Some(Heard { due, outcome })
    };
    (heard.into_iter().filter_map(outcome).collect(), unheard)
}

/// Whether somebody hears an event of this type at the element. Handlers in attributes that aren't
/// read yet may be such listeners.
fn hears(page: &Page, owner: NodeId, kind: &str) -> bool {
    let host = page.host.borrow();
    let events = page.agent.borrow().events.clone();
    let events = events.borrow();
    if !host.dom.is_live(owner) {
        return false;
    }
    if host.dom.has_handler_attribute_changes() {
        return true;
    }
    let mut around = std::iter::successors(Some(owner), |&node| host.dom.parent(node));
    let mut is_near = || around.any(|node| events.has_listener(TargetKey::Node(node), kind));
    events.has_type(kind) && (kind == "error" || is_near())
}

/// Those that had nothing to load come first.
fn tell<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>, heard: &[Heard]) {
    let last = |heard: &Heard| {
        let kind = if heard.outcome.is_loaded {
            "load"
        } else {
            "error"
        };
        (heard.due.owner, kind)
    };
    let at_once = heard.iter().flat_map(|heard| {
        let replaced =
            std::iter::repeat_n((heard.due.owner, "load"), heard.due.changes as usize - 1);
        replaced.chain((!heard.outcome.was_asked_for).then(|| last(heard)))
    });
    let loaded = heard
        .iter()
        .filter(|heard| heard.outcome.was_asked_for)
        .map(last);
    for (owner, kind) in at_once.chain(loaded).collect::<Vec<_>>() {
        if hears(&loader.page, owner, kind) {
            let element = frames::owner_expression(owner);
            document_load::fire::<E>(loader.cx, &loader.page, &element, kind);
        }
    }
}
