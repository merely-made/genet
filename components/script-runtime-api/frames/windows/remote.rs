use super::*;
use crate::Runtime;
use std::collections::{BTreeSet, VecDeque};
mod sites;
pub(crate) mod tree;
use sites::{Guest, Mount};

pub(crate) struct Document {
    pub(crate) source: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) referrer: String,
}

struct Packet {
    sender: Option<ContextKey>,
    recipient: Option<ContextKey>,
    origin: String,
    target: String,
    data: String,
}

impl Packet {
    fn accepts(&self, origin: &str) -> bool {
        match self.target.as_str() {
            "*" => true,
            "/" => origin != "null" && self.origin == origin,
            _ => origin != "null" && self.target == origin,
        }
    }
}

enum Reply {
    Access(String),
    Message(Packet),
    Load(Box<PendingNavigation>),
    Navigate { address: String, replace: bool },
    Disown,
    Close,
}

#[derive(Default)]
pub(crate) struct Routes {
    pub(crate) pending: BTreeMap<RealmId, Document>,
    to_page: BTreeMap<RealmId, VecDeque<Packet>>,
    guests: BTreeMap<RealmId, Guest>,
    mount: Option<Mount>,
    pub(crate) guest: bool,

    remote_trees: BTreeMap<RealmId, tree::Tree>,
    viewers: BTreeMap<RealmId, BTreeSet<RealmId>>,
}

impl FrameState {
    pub(crate) fn child_count(&self, realm: RealmId) -> usize {
        self.routes
            .remote_trees
            .get(&realm)
            .map(|copy| {
                copy.rows.first().map_or(0, |(root, _, _)| {
                    copy.rows
                        .iter()
                        .filter(|(_, parent, _)| parent.as_ref() == Some(root))
                        .count()
                })
            })
            .unwrap_or_else(|| {
                self.records
                    .values()
                    .filter(|record| record.parent == realm)
                    .count()
            })
    }

    pub(crate) fn has_pending_pages(&self) -> bool {
        !self.routes.pending.is_empty()
            || self.routes.to_page.values().any(|queue| !queue.is_empty())
            || self
                .routes
                .guests
                .values()
                .any(|guest| !guest.replies.is_empty())
    }
}

impl Routes {
    pub(crate) fn contains(&self, realm: RealmId) -> bool {
        self.to_page.contains_key(&realm)
    }

    pub(crate) fn attach(&mut self, realm: RealmId, document: Document) {
        self.pending.insert(realm, document);
        self.to_page.insert(realm, VecDeque::new());
    }

    fn retire(&mut self, realm: RealmId) -> BTreeSet<RealmId> {
        self.pending.remove(&realm);
        self.to_page.remove(&realm);
        self.remote_trees.remove(&realm);
        for viewers in self.viewers.values_mut() {
            viewers.remove(&realm);
        }
        self.viewers.remove(&realm).unwrap_or_default()
    }
}

pub(crate) fn retire<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    realm: RealmId,
) {
    let viewers = agent.borrow_mut().frames.routes.retire(realm);
    for viewer in viewers {
        let hook = agent
            .borrow()
            .task_hooks
            .get(&(viewer, "__remoteEvent"))
            .cloned();
        let Some(hook) = hook.as_ref().and_then(|v| v.downcast_ref::<E::Value>()) else {
            continue;
        };
        let event = cx.make_string("retire");
        let key = cx.make_string(&realm.to_string());
        if let (Ok(event), Ok(key)) = (event, key) {
            let _ = invoke::<E>(cx, hook, &[event, key]);
        }
    }
}

pub(crate) fn route_load(
    frames: &mut FrameState,
    mut load: PendingNavigation,
) -> Option<PendingNavigation> {
    let Some(owner) = frames.guest_owner(load.target) else {
        return Some(load);
    };
    if !asker::is_web(&load.request.url) || load.history_traversal.is_some() {
        return None;
    }
    if let Some((source, form)) = load.source_form {
        if !frames.form_submission_allowed(source) {
            return None;
        }
        load.source_form = Some((owner, form));
    }
    load.target = owner;
    frames
        .routes
        .guests
        .get_mut(&owner)?
        .replies
        .push_back(Reply::Load(Box::new(load)));
    None
}

pub(crate) struct Source;
impl<E: ScriptEngine> NativeFn<E> for Source {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.make_null());
        };
        let Ok(sender) = text::<E>(cx, 0)?.parse::<RealmId>() else {
            return Ok(cx.make_null());
        };
        let viewer = cx.current_realm();
        if !agent.borrow().frames.from_opener(viewer, sender) {
            return Ok(cx.make_null());
        }
        view_from::<E>(cx, viewer, sender)
    }
}

pub(crate) struct NavigateOpener;

impl<E: ScriptEngine> NativeFn<E> for NavigateOpener {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        let Ok(sender) = text::<E>(cx, 0)?.parse::<RealmId>() else {
            return Ok(cx.undefined());
        };
        let viewer = cx.current_realm();
        let address = text::<E>(cx, 1)?;
        let replace = text::<E>(cx, 2)? == "replace";
        {
            let a = agent.borrow();
            let frames = &a.frames;
            let context = frames
                .context_of(sender)
                .and_then(|id| frames.tree.as_ref()?.get(id));
            if !frames.routes.contains(sender)
                || frames.opener(sender) != Some(viewer)
                || !frames.window_open(viewer)
                || !asker::is_web(&address)
                || context.is_none_or(|c| {
                    c.sandbox().contains(SandboxFlags::NAVIGATION)
                        || c.sandbox().contains(SandboxFlags::TOP_NAVIGATION)
                })
            {
                return Ok(cx.undefined());
            }
        }
        navigate_context::<E>(cx, sender, viewer, &address, replace)
    }
}

pub(crate) struct Respond;
impl<E: ScriptEngine> NativeFn<E> for Respond {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        let sender = cx.current_realm();
        let action = text::<E>(cx, 0)?;
        if action == "frame" {
            return tree::frame_action::<E>(cx, &agent);
        }
        if action == "mount" {
            sites::mount::<E>(cx, &agent)?;
            return Ok(cx.undefined());
        }
        let Some(owner) = agent.borrow().frames.guest_owner(sender) else {
            return Ok(cx.undefined());
        };
        let reply = match action.as_str() {
            "access" => Reply::Access(text::<E>(cx, 1)?),
            "post" => Reply::Message(Packet {
                sender: None,
                recipient: None,
                origin: agent.borrow().frames.origin(sender),
                data: text::<E>(cx, 1)?,
                target: text::<E>(cx, 2)?,
            }),
            "navigate" | "replace" => {
                let input = text::<E>(cx, 1)?;
                let base = agent
                    .borrow()
                    .hosts
                    .get(&sender)
                    .and_then(|host| host.borrow().document_base_url());
                let address = crate::fetch::resolve_against(base.as_deref(), &input);
                if !asker::is_web(&address) {
                    return Ok(cx.undefined());
                }
                Reply::Navigate {
                    address,
                    replace: action == "replace",
                }
            },
            "disown" => Reply::Disown,
            "close" => Reply::Close,
            _ => return Ok(cx.undefined()),
        };
        if let Some(guest) = agent.borrow_mut().frames.routes.guests.get_mut(&owner) {
            guest.replies.push_back(reply);
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn post<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    source: RealmId,
    target: RealmId,
    offset: usize,
    requested: String,
) -> Result<E::Value, E::Error> {
    let hook = {
        let a = agent.borrow();
        if !a.frames.from_opener(source, target) {
            return Ok(cx.undefined());
        }
        a.task_hooks.get(&(source, "__remoteWire")).cloned()
    };
    let Some(hook) = hook
        .as_ref()
        .and_then(|value| value.downcast_ref::<E::Value>())
    else {
        return Ok(cx.undefined());
    };
    let args = [cx.arg(offset), cx.arg(offset + 1), cx.arg(offset + 2)];
    let wire = invoke::<E>(cx, hook, &args)?;
    let data = cx.value_to_string(&wire)?;
    let mut a = agent.borrow_mut();
    let origin = a.frames.origin(source);
    let sender = Some(a.frames.frame_key(source));
    if let Some(queue) = a.frames.routes.to_page.get_mut(&target) {
        queue.push_back(Packet {
            sender,
            recipient: None,
            origin,
            target: requested,
            data,
        });
    }
    Ok(cx.undefined())
}

impl<E: ScriptEngine> Runtime<E> {
    pub(super) fn disconnect_retired_opener(&mut self) -> Result<(), E::Error> {
        let pages = self.remote_pages.clone();
        for (realm, page) in pages {
            if self.agent.borrow().frames.opener(realm).is_some() {
                continue;
            }
            let mut remote = page.borrow_mut();
            let top = remote.agent.borrow().frames.guest_realm(realm);
            if let Some(top) = top {
                self.connect_guest(&mut remote, realm, top, None)?;
            }
        }
        Ok(())
    }

    pub fn remote_window_count(&self) -> usize {
        self.remote_pages.len()
    }

    pub(crate) fn site_agents(&self) -> impl Iterator<Item = &Rc<RefCell<Runtime<E>>>> {
        let mut seen = std::collections::BTreeSet::new();
        self.remote_pages
            .values()
            .chain(self.surviving_agents.iter())
            .filter(move |handle| seen.insert(Rc::as_ptr(handle)))
    }

    pub(crate) fn drive_pages(&mut self, now_ms: Option<f64>) -> Result<usize, E::Error> {
        let mut work = 0;
        for site in &self.surviving_agents {
            let mut agent = site.borrow_mut();
            work += agent.deliver_storage_news() + agent.deliver_indexeddb_events();
            let n = agent.run_one_timer_task(now_ms)?;
            if n != 0 {
                agent.perform_microtask_checkpoint();
            }
            work += n;
        }
        self.surviving_agents
            .retain(|site| site.borrow().has_live_windows());
        let pending = std::mem::take(&mut self.agent.borrow_mut().frames.routes.pending);
        for (realm, document) in pending {
            self.spawn_page(realm, document)?;
            work += 1;
        }
        let mut closing = Vec::new();
        let mut driven = std::collections::BTreeSet::new();
        let realms: Vec<_> = self.remote_pages.keys().copied().collect();
        for realm in realms {
            let handle = self.remote_pages.get(&realm).expect("active page").clone();
            let mut remote = handle.borrow_mut();
            let (mut inbox, expected, opener) = {
                let mut a = self.agent.borrow_mut();
                let Some(queue) = a.frames.routes.to_page.get_mut(&realm) else {
                    closing.push(realm);
                    continue;
                };
                (
                    std::mem::take(queue),
                    a.frames.origin(realm),
                    a.frames.opener(realm),
                )
            };
            let Some(top) = remote.agent.borrow().frames.guest_realm(realm) else {
                closing.push(realm);
                continue;
            };
            let actual = remote.agent.borrow().frames.origin(top);
            if expected != actual || actual == "null" {
                closing.push(realm);
                continue;
            }
            self.connect_guest(&mut remote, realm, top, opener)?;
            while let Some(message) = inbox.pop_front() {
                if let Some(viewer) = opener {
                    work +=
                        remote.deliver(top, None, &self.agent.borrow().frames, viewer, message)?;
                }
            }
            let fired = if driven.insert(Rc::as_ptr(&handle)) {
                let events = remote.deliver_storage_news() + remote.deliver_indexeddb_events();
                events + remote.run_one_timer_task(now_ms)?
            } else {
                0
            };
            if fired != 0 {
                remote.perform_microtask_checkpoint();
                work += 1;
            }
            let replies = std::mem::take(
                &mut remote
                    .agent
                    .borrow_mut()
                    .frames
                    .routes
                    .guests
                    .get_mut(&realm)
                    .unwrap()
                    .replies,
            );
            let mut replies = replies;
            self.reflect_guest(&remote, realm, top, opener)?;
            let requested_close = !remote.agent.borrow().frames.window_open(top);
            while let Some(reply) = replies.pop_front() {
                if let Reply::Load(load) = reply {
                    let allow = self.agent.borrow().top_level_navigation_policy.clone();
                    if allow.is_none_or(|policy| policy(&load.request.url)) {
                        self.agent
                            .borrow_mut()
                            .frames
                            .pending_navigations
                            .push(*load);
                        self.call_task_top("__queueFrameStep", &["navigate"])?;
                        work += 1;
                    }
                    continue;
                }
                let Some(viewer) = self.agent.borrow().frames.opener(realm) else {
                    continue;
                };
                match reply {
                    Reply::Load(_) => unreachable!(),
                    Reply::Access(name) => {
                        reports::property(&self.agent.borrow(), realm, viewer, &name);
                    },
                    Reply::Message(packet) => {
                        work += self.deliver(
                            viewer,
                            Some(realm),
                            &remote.agent.borrow().frames,
                            top,
                            packet,
                        )?;
                    },
                    Reply::Navigate { address, replace } => {
                        let mode = if replace { "replace" } else { "assign" };
                        self.call_task(
                            viewer,
                            "__remoteEvent",
                            &["navigate", &realm.to_string(), &address, mode],
                        )
                        .map_err(|e| self.engine_error(&e.to_string()))?;
                        work += 1;
                    },
                    Reply::Disown => {
                        let mut a = self.agent.borrow_mut();
                        if let Some(id) = a.frames.context_of(realm) {
                            if let Some(tree) = a.frames.tree.as_mut() {
                                tree.disown(id);
                            }
                        }
                    },
                    Reply::Close => {
                        let mut a = self.agent.borrow_mut();
                        if viewer == a.frames.top_realm()
                            && a.frames
                                .context_of(viewer)
                                .and_then(|id| a.frames.tree.as_ref()?.get(id))
                                .is_some_and(|c| c.history().len() == 1)
                        {
                            a.frames.windows.host_close = true;
                        }
                    },
                }
            }
            if requested_close {
                closing.push(realm);
            }
        }
        for realm in closing {
            if let Some(handle) = self.remote_pages.remove(&realm) {
                handle.borrow_mut().remove_guest(realm)?;
                if !self
                    .remote_pages
                    .values()
                    .any(|other| Rc::ptr_eq(other, &handle))
                    && handle.borrow().has_live_windows()
                {
                    self.surviving_agents.push(handle);
                }
            }
            if self.agent.borrow_mut().frames.detach_subtree(realm) {
                self.call_task_top("__queueFrameStep", &["teardown"])?;
            }
        }
        Ok(work)
    }
}
