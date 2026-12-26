use std::cell::RefCell;
use std::rc::Rc;

use script_engine_api::{RealmId, ScriptEngine};

use crate::checkpoint::{self, no_script_is_running};
use crate::dom::markup_insertion::{ReadyState, refresh_names};
use crate::frames;
use crate::modules::{Loader, Page, STEP_AS_TASK, Step};
use crate::scripts::{self, Deferred};
use crate::style_events;
use crate::{AgentState, NodeId};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Stage {
    #[default]
    Loaded,
    Parsing,
    Deferred,
    Content,
    Waiting,
}

#[derive(Default)]
pub(crate) struct DocumentLoad {
    stage: Stage,
    images: u32,
    owner_event_running: bool,
    owner_event_muted: bool,
}

impl DocumentLoad {
    pub(crate) fn begin(&mut self) {
        self.stage = Stage::Parsing;
        self.owner_event_muted |= self.owner_event_running;
    }

    pub(crate) fn abandon(&mut self) {
        self.stage = Stage::Loaded;
    }

    pub(crate) fn is_parsing(&self) -> bool {
        self.stage == Stage::Parsing
    }

    pub(crate) fn image_started(&mut self) {
        self.images += 1;
    }

    pub(crate) fn image_ended(&mut self) {
        self.images = self.images.saturating_sub(1);
    }
}

pub(crate) fn reconsider(agent: &Rc<RefCell<AgentState>>, realm: RealmId) {
    if let Some(page) = Page::of(agent, realm) {
        if page.host.borrow().load.stage == Stage::Waiting {
            page.queue(Step::Advance, STEP_AS_TASK);
        }
    }
}

fn set_ready_state<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    page: &Page,
    state: ReadyState,
) {
    page.host.borrow_mut().markup.ready_state = state;
    fire::<E>(cx, page, "document", "readystatechange");
}

pub(crate) fn fire<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    page: &Page,
    target: &str,
    event_type: &str,
) {
    let bubbles = event_type == "DOMContentLoaded";
    let sent = frames::dispatch_user_agent_event_in_realm::<E>(
        cx, page.realm, target, event_type, bubbles,
    );
    if let Err(error) = sent {
        let message = format!("The {event_type} event could not be sent: {error:?}");
        page.host.borrow_mut().console.push(message);
    }
    checkpoint::clean_up_after_script::<E>(cx, &page.agent);
}

pub(crate) fn end_parsing<'cx, E: ScriptEngine + 'cx>(loader: &mut Loader<'_, 'cx, E>) {
    refresh_names(loader);
    let page = loader.page.clone();
    checkpoint::image_births_from_call::<E>(loader.cx, &page.agent);
    style_events::collect(&page.agent, page.realm, &page.host, true);
    page.host.borrow_mut().load.stage = Stage::Deferred;
    set_ready_state::<E>(loader.cx, &loader.page, ReadyState::Interactive);
}

pub(crate) fn advance<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
) -> Option<NodeId> {
    loop {
        let stage = loader.page.host.borrow().load.stage;
        match stage {
            Stage::Loaded | Stage::Parsing => return None,
            Stage::Deferred => {
                let next = loader.page.host.borrow_mut().scripts.next_deferred();
                match next {
                    Some(Deferred::Ready(node)) => scripts::execute(loader, node),
                    Some(Deferred::Awaited(node)) => return Some(node),
                    None => loader.page.host.borrow_mut().load.stage = Stage::Content,
                }
            },
            Stage::Content if !no_script_is_running(&loader.page.agent) => {
                loader.page.queue(Step::Advance, STEP_AS_TASK);
                return None;
            },
            Stage::Content => {
                loader.page.host.borrow_mut().load.stage = Stage::Waiting;
                fire::<E>(loader.cx, &loader.page, "document", "DOMContentLoaded");
            },
            Stage::Waiting => {
                finish::<E>(loader.cx, &loader.page.agent, loader.page.realm);
                return None;
            },
        }
    }
}

fn is_complete(page: &Page) -> bool {
    let frames = &page.agent.borrow().frames;
    let host = page.host.borrow();
    host.load.stage == Stage::Waiting
        && host.load.images == 0
        && !host.scripts.any_awaited()
        && host.style_events.is_empty()
        && !frames.any_loading_in(page.realm)
        && !frames.document_is_detached(page.realm)
}

pub(crate) fn finish<'cx, E: ScriptEngine + 'cx>(
    cx: &mut E::CallCx<'cx>,
    agent: &Rc<RefCell<AgentState>>,
    realm: RealmId,
) {
    let mut next = Page::of(agent, realm);
    while let Some(page) = next {
        if !is_complete(&page) {
            return;
        }
        page.host.borrow_mut().load.stage = Stage::Loaded;
        set_ready_state::<E>(cx, &page, ReadyState::Complete);
        fire::<E>(cx, &page, "window", "load");
        next = tell_owner::<E>(cx, &page);
    }
}

fn tell_owner<'cx, E: ScriptEngine + 'cx>(cx: &mut E::CallCx<'cx>, page: &Page) -> Option<Page> {
    let (parent, owner) = page.agent.borrow_mut().frames.mark_loaded(page.realm)?;
    let parent = Page::of(&page.agent, parent)?;
    if page.host.borrow().load.owner_event_muted {
        return Some(parent);
    }
    page.host.borrow_mut().load.owner_event_running = true;
    fire::<E>(cx, &parent, &frames::owner_expression(owner), "load");
    page.host.borrow_mut().load.owner_event_running = false;
    Some(parent)
}
