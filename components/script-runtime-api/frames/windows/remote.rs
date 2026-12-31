use super::*;
use crate::Runtime;
use std::collections::VecDeque;

pub(crate) struct Document {
    pub(crate) source: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) referrer: String,
}

struct Packet {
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
    Message(Packet),
    Navigate { address: String, replace: bool },
    Disown,
    Close,
}

#[derive(Default)]
pub(crate) struct Routes {
    pub(crate) pending: BTreeMap<RealmId, Document>,
    to_page: BTreeMap<RealmId, VecDeque<Packet>>,
    replies: VecDeque<Reply>,
    pub(crate) guest: bool,
    opener_length: Option<usize>,
    remote_lengths: BTreeMap<RealmId, usize>,
}

impl FrameState {
    pub(crate) fn child_count(&self, realm: RealmId) -> usize {
        self.routes
            .remote_lengths
            .get(&realm)
            .copied()
            .unwrap_or_else(|| {
                self.records
                    .values()
                    .filter(|record| record.parent == realm)
                    .count()
            })
    }

    pub(crate) fn has_pending_pages(&self) -> bool {
        !self.routes.pending.is_empty()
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

    pub(crate) fn retire(&mut self, realm: RealmId) {
        self.pending.remove(&realm);
        self.to_page.remove(&realm);
        self.remote_lengths.remove(&realm);
    }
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
        if agent.borrow().frames.opener(sender) != Some(viewer) {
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
        if !agent.borrow().frames.routes.guest || sender != agent.borrow().frames.top_realm() {
            return Ok(cx.undefined());
        }
        let action = text::<E>(cx, 0)?;
        let reply = match action.as_str() {
            "post" => Reply::Message(Packet {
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
        agent.borrow_mut().frames.routes.replies.push_back(reply);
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
        if a.frames.opener(target) != Some(source) {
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
    if let Some(queue) = a.frames.routes.to_page.get_mut(&target) {
        queue.push_back(Packet {
            origin,
            target: requested,
            data,
        });
    }
    Ok(cx.undefined())
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn remote_window_count(&self) -> usize {
        self.remote_pages.len()
    }

    fn spawn_page(&mut self, realm: RealmId, document: Document) -> Result<(), E::Error> {
        let mut remote = Runtime::<E>::new()?;
        let (connected, window, storage, host) = {
            let a = self.agent.borrow();
            let Some(host) = a.hosts.get(&realm) else {
                return Ok(());
            };
            (
                a.frames
                    .opener(realm)
                    .map(|viewer| a.frames.child_count(viewer)),
                a.frames.storage_window(realm, a.window),
                a.page_storage.clone(),
                host.clone(),
            )
        };
        remote.set_page_storage(storage, window);
        remote.set_base_url(&document.url)?;
        remote.set_document_response_headers(document.headers);
        {
            let mut a = remote.agent.borrow_mut();
            a.frames.initialize(&document.url);
            a.frames.routes.guest = true;
        }
        {
            let source = host.borrow();
            let mut dest = remote.host.borrow_mut();
            dest.fetch = source.fetch.clone();
            dest.script_loader = source.script_loader.clone();
            dest.document_referrer = document.referrer;
            dest.viewport_size = source.viewport_size;
        }
        if let Some(count) = connected {
            remote.agent.borrow_mut().frames.routes.opener_length = Some(count);
            remote.call_task_top("__remoteEvent", &["connect", &count.to_string()])?;
        }
        remote.parse_document_interleaved(&document.source, &crate::NoScriptLoader);
        remote.perform_microtask_checkpoint();
        self.remote_pages.insert(realm, remote);
        Ok(())
    }

    pub(crate) fn drive_pages(&mut self) -> Result<usize, E::Error> {
        let mut work = 0;
        let pending = std::mem::take(&mut self.agent.borrow_mut().frames.routes.pending);
        for (realm, document) in pending {
            self.spawn_page(realm, document)?;
            work += 1;
        }
        let mut closing = Vec::new();
        let realms: Vec<_> = self.remote_pages.keys().copied().collect();
        for realm in realms {
            let remote = self.remote_pages.get_mut(&realm).expect("active page");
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
            let top = remote.top_realm();
            let actual = remote.agent.borrow().frames.origin(top);
            if expected != actual || actual == "null" {
                closing.push(realm);
                continue;
            }
            let count = opener.map(|viewer| self.agent.borrow().frames.child_count(viewer));
            let previous = remote.agent.borrow().frames.routes.opener_length;
            if count != previous {
                remote.agent.borrow_mut().frames.routes.opener_length = count;
                if let Some(n) = count {
                    remote.call_task_top("__remoteEvent", &["length", &n.to_string()])?;
                } else {
                    remote.call_task_top("__remoteEvent", &["disconnect"])?;
                }
            }
            while let Some(message) = inbox.pop_front() {
                if message.accepts(&actual) && opener.is_some() {
                    remote.call_task_top(
                        "__remoteEvent",
                        &["message", "", &message.origin, &message.data],
                    )?;
                    work += 1;
                }
            }
            let fired = remote.run_one_timer_task(None)?;
            if fired != 0 {
                remote.perform_microtask_checkpoint();
                work += 1;
            }
            let replies = std::mem::take(&mut remote.agent.borrow_mut().frames.routes.replies);
            let mut replies = replies;
            let length = remote.agent.borrow().frames.child_count(top);
            self.agent
                .borrow_mut()
                .frames
                .routes
                .remote_lengths
                .insert(realm, length);
            let requested_close = remote.take_window_close_request();
            while let Some(reply) = replies.pop_front() {
                let Some(viewer) = self.agent.borrow().frames.opener(realm) else {
                    break;
                };
                match reply {
                    Reply::Message(packet) => {
                        let origin = self.agent.borrow().frames.origin(viewer);
                        if packet.origin == expected && packet.accepts(&origin) {
                            self.call_task(
                                viewer,
                                "__remoteEvent",
                                &["message", &realm.to_string(), &packet.origin, &packet.data],
                            )
                            .map_err(|e| self.engine_error(&e.to_string()))?;
                            work += 1;
                        }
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
                if self.agent.borrow_mut().frames.detach_subtree(realm) {
                    self.call_task_top("__queueFrameStep", &["teardown"])?;
                }
            }
        }
        for realm in closing {
            self.remote_pages.remove(&realm);
        }
        Ok(work)
    }
}
