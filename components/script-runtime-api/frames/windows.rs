use super::*;
use genet_page_storage::WindowId;

mod features;
mod presentations;
pub(crate) mod remote;
pub(crate) mod reports;
pub(crate) use features::Features;
pub use genet_host_api::{WindowAnswer, WindowPlace, WindowRequest};

type Policy = Rc<dyn Fn(&WindowRequest) -> WindowAnswer>;

#[derive(Default)]
pub(super) struct Windows {
    policy: Option<Policy>,
    created: Option<Rc<RefCell<presentations::Admissions>>>,
    storage: BTreeMap<BrowsingContextId, WindowId>,
    host_close: bool,
    pub(super) closing: std::collections::VecDeque<RealmId>,
    pub(super) unloading: usize,
    pub(super) inherited: BTreeMap<BrowsingContextId, browsing_context_api::OpenerPolicies>,
    report: Option<Rc<dyn Fn(reports::OpenerReport)>>,
    tracking: reports::Tracking,
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub fn set_window_policy(&mut self, policy: impl Fn(&WindowRequest) -> WindowAnswer + 'static) {
        self.agent.borrow_mut().frames.windows.policy = Some(Rc::new(policy));
    }

    fn window_realm(&self, id: WindowId) -> Option<RealmId> {
        let state = self.agent.borrow();
        let frames = &state.frames;
        let context = frames
            .windows
            .storage
            .iter()
            .find_map(|(&context, &window)| (window == id).then_some(context))?;
        frames
            .realm_of(context)
            .filter(|&realm| frames.window_open(realm))
    }

    pub fn presented_window(&self, id: WindowId) -> Option<(Option<RealmId>, SharedHost, String)> {
        let Some(realm) = self.window_realm(id) else {
            let (_, host, address) = self.window_agent(id)?.borrow().presented_window(id)?;
            return Some((None, host, address));
        };
        let (local, host) = if let Some(page) = self.remote_pages.get(&realm) {
            let remote = page.borrow();
            let guest = remote.agent.borrow().frames.guest_realm(realm)?;
            (None, remote.host_in_realm(guest).ok()?)
        } else {
            (Some(realm), self.host_in_realm(realm).ok()?)
        };
        let url = host
            .borrow()
            .shown_address()
            .unwrap_or("about:blank")
            .to_owned();
        Some((local, host, url))
    }

    pub fn with_window_input(
        &mut self,
        id: WindowId,
        expected: &SharedHost,
        node: NodeId,
        dispatch: impl FnOnce(&mut Self, NodeId) -> Result<(), E::Error>,
    ) -> Result<(), E::Error> {
        let Some(realm) = self.window_realm(id) else {
            if let Some(site) = self.window_agent(id) {
                return site
                    .borrow_mut()
                    .with_window_input(id, expected, node, dispatch);
            }
            return Ok(());
        };
        let Some((_, host, _)) = self.presented_window(id) else {
            return Ok(());
        };
        if !Rc::ptr_eq(expected, &host) || !host.borrow().dom.is_live(node) {
            return Ok(());
        }
        if let Some(page) = self.remote_pages.get(&realm) {
            dispatch(&mut page.borrow_mut(), node)
        } else {
            dispatch(self, node)
        }
    }

    pub fn dismiss_window(&mut self, id: WindowId) -> Result<(), E::Error> {
        if let Some(realm) = self.window_realm(id) {
            self.agent
                .borrow_mut()
                .frames
                .windows
                .closing
                .push_back(realm);
            self.call_task_top("__queueFrameStep", &["closeWindow"])?;
        } else if let Some(site) = self.window_agent(id) {
            return site.borrow_mut().dismiss_window(id);
        }
        Ok(())
    }

    pub fn take_window_close_request(&mut self) -> bool {
        std::mem::take(&mut self.agent.borrow_mut().frames.windows.host_close)
    }
}

impl FrameState {
    pub(super) fn realm_of(&self, context: BrowsingContextId) -> Option<RealmId> {
        self.contexts
            .iter()
            .find_map(|(&realm, &id)| (context == id).then_some(realm))
    }

    pub(super) fn root_of(&self, realm: RealmId) -> RealmId {
        self.tree
            .as_ref()
            .and_then(|tree| tree.top_of(self.context_of(realm)?))
            .and_then(|root| self.realm_of(root))
            .unwrap_or(self.top_realm())
    }

    pub(super) fn opener(&self, realm: RealmId) -> Option<RealmId> {
        self.realm_of(self.tree.as_ref()?.opener_of(self.context_of(realm)?)?)
    }

    pub(crate) fn opened_roots(&self) -> impl Iterator<Item = RealmId> + '_ {
        self.windows
            .storage
            .keys()
            .filter_map(|&id| self.realm_of(id))
    }

    pub(super) fn opened(&self, realm: RealmId) -> bool {
        self.context_of(realm)
            .is_some_and(|id| self.windows.storage.contains_key(&id))
    }

    pub(crate) fn storage_window(&self, realm: RealmId, host: WindowId) -> WindowId {
        self.context_of(self.root_of(realm))
            .and_then(|id| self.windows.storage.get(&id).copied())
            .unwrap_or(host)
    }

    pub(super) fn retire_window(&mut self, context: BrowsingContextId) -> Option<WindowId> {
        self.windows.tracking.remove(context);
        self.windows.inherited.remove(&context);
        self.windows.storage.remove(&context)
    }
}

fn activation<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    realm: RealmId,
    consume: bool,
) -> Result<bool, E::Error> {
    let hook = agent
        .borrow()
        .task_hooks
        .get(&(realm, "__windowActivation"))
        .cloned();
    let Some(hook) = hook.as_ref().and_then(|v| v.downcast_ref::<E::Value>()) else {
        return Ok(false);
    };
    let action = cx.make_string(if consume { "consume" } else { "read" })?;
    let value = invoke::<E>(cx, hook, &[action])?;
    Ok(cx.value_to_string(&value)? == "1")
}

fn reserved(target: &str) -> bool {
    ["_self", "_parent", "_top"]
        .iter()
        .any(|s| target.eq_ignore_ascii_case(s))
}

pub(crate) fn choose<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    from: RealmId,
    name: &str,
    request: &mut crate::FetchRequest,
    features: &Features,
) -> Result<Option<RealmId>, E::Error> {
    let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return Ok(None);
    };
    let Some(parent) = agent.borrow().hosts.get(&from).cloned() else {
        return Ok(None);
    };
    let base = parent
        .borrow()
        .base_url
        .clone()
        .unwrap_or_else(|| "about:blank".into());
    agent.borrow_mut().frames.initialize(&base);
    if agent.borrow().frames.windows.unloading != 0
        || !agent.borrow().frames.document_is_active(from)
    {
        return Ok(None);
    }
    request.user_activation = activation::<E>(cx, &agent, from, false)?;
    if features.noreferrer {
        request.referrer_policy = "no-referrer".to_owned();
    }
    if name.is_empty() || reserved(name) || !features.noopener {
        if let Some(target) = navigation_target::<E>(cx, from, name) {
            return Ok(Some(target));
        }
        if reserved(name) {
            return Ok(None);
        }
    }
    let Some(source) = agent.borrow().frames.context_of(from) else {
        return Ok(None);
    };
    let blocked = agent
        .borrow()
        .frames
        .tree
        .as_ref()
        .and_then(|tree| tree.get(source))
        .is_none_or(|context| context.sandbox().contains(SandboxFlags::POPUPS));
    if blocked {
        return Ok(None);
    }
    let (source_window, policy) = presentations::policy(&agent.borrow(), from);
    let Some(policy) = policy else {
        return Ok(None);
    };
    let name = if name.eq_ignore_ascii_case("_blank") {
        ""
    } else {
        name
    };
    let document_base = parent.borrow().document_base_url().unwrap_or(base);
    let address = crate::fetch::resolve_against(Some(&document_base), &request.url);
    name_asker(&parent.borrow(), from, request);
    let ask = WindowRequest {
        address,
        name: name.to_owned(),
        asker: Asker::of(request),
        has_activation: request.user_activation,
        is_popup: features.popup,
        place: features.place,
        has_opener: !features.noopener,
    };
    let answer = policy(&ask);
    if answer == WindowAnswer::Refuse {
        return Ok(None);
    }
    if request.user_activation {
        let group = {
            let a = agent.borrow();
            a.frames.realm_tree(a.frames.root_of(from))
        };
        for realm in group {
            activation::<E>(cx, &agent, realm, true)?;
        }
    }
    if answer == WindowAnswer::HandOver {
        return Ok(None);
    }
    let (context, scripts) = {
        let mut a = agent.borrow_mut();
        let inherited = (!features.noopener).then(|| reports::inherited_policy(&a, from));
        let creator = a.frames.root_of(from);
        let owner = a.frames.context_of(creator);
        let origin = a.frames.origin_in_tree(from).cloned();
        let tree = a.frames.tree.as_mut().expect("initialized");
        let Some(id) = tree.create_window(source, name, features.noopener, features.popup) else {
            return Ok(None);
        };
        let context = tree.get_mut(id).expect("new window");
        context.set_asker(ask.asker.clone());
        let scripts = !context.sandbox().contains(SandboxFlags::SCRIPTS);
        if !features.noopener {
            a.frames.windows.tracking.open(id, owner, origin, &ask.address);
        }
        if let Some(policy) = inherited {
            a.frames.windows.inherited.insert(id, policy);
        }
        let window = WindowId::next();
        if !features.noopener {
            let opener = a.frames.storage_window(from, a.window);
            a.page_storage.areas().copy_window(opener, window);
        }
        a.frames.windows.storage.insert(id, window);
        (id, scripts)
    };
    let plan = {
        let host = parent.borrow();
        DocumentPlan {
            document_referrer: if features.noreferrer {
                String::new()
            } else {
                ask.asker.referrer.clone()
            },
            encoding: DocumentEncoding::default(),
            format: DocumentFormat::default(),
            decode_options: host.dom.html_decode_options(),
            container: None,
            reuse_host: None,
            context,
            key: None,
            document_url: "about:blank".into(),
            about_base_url: Some(document_base),
            source: None,
            scripts,
            lazy: false,
            initial_blank: true,
            referrer_policy: ask.asker.referrer_policy.clone(),
            response_headers: Vec::new(),
            viewport_size: host.viewport_size,
            seams: HostSeams {
                fetch: host.fetch.clone(),
                script_loader: host.script_loader.clone(),
                websocket: host.websocket.clone(),
                webrtc_factory: host.webrtc_factory.clone(),
                worker_wake: host.worker_wake.clone(),
                secure_context: host.secure_context,
            },
        }
    };
    match open_document_realm::<E>(cx, &agent, plan) {
        Ok(realm) => {
            let mut a = agent.borrow_mut();
            let windows = &mut a.frames.windows;
            if let Some(queue) = &windows.created {
                queue
                    .borrow_mut()
                    .push(source_window, windows.storage[&context], ask);
            }
            Ok(Some(realm))
        },
        Err(error) => {
            let mut a = agent.borrow_mut();
            if let Some(id) = a.frames.retire_window(context) {
                a.page_storage.areas().close_window(id);
            }
            if let Some(tree) = a.frames.tree.as_mut() {
                tree.discard(context);
            }
            Err(cx.error(&error.to_string()))
        },
    }
}

fn text<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<String, E::Error> {
    let value = cx.arg(i);
    cx.value_to_string(&value)
}

pub(super) struct Open;
impl<E: ScriptEngine> NativeFn<E> for Open {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let from = cx.caller_realm();
        let url = text::<E>(cx, 0)?;
        let name = text::<E>(cx, 1)?;
        let features = Features::parse(&text::<E>(cx, 2)?);
        let name = if name.is_empty() { "_blank" } else { &name };
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.make_null());
        };
        let base = agent
            .borrow()
            .hosts
            .get(&from)
            .and_then(|h| h.borrow().document_base_url())
            .and_then(|s| url::Url::parse(&s).ok());
        let address = if url.is_empty() {
            "about:blank".to_owned()
        } else if let Ok(parsed) = url::Url::options().base_url(base.as_ref()).parse(&url) {
            parsed.to_string()
        } else {
            return cx.make_string("invalid");
        };
        let mut request = navigation_get(&address);
        let Some(target) = choose::<E>(cx, from, name, &mut request, &features)? else {
            return Ok(cx.make_null());
        };
        if !url.is_empty()
            && !(address == "about:blank"
                && agent.borrow().frames.origin_in_tree(target).is_some()
                && agent
                    .borrow()
                    .frames
                    .tree
                    .as_ref()
                    .and_then(|tree| tree.get(agent.borrow().frames.context_of(target)?))
                    .is_some_and(|context| context.document().initial_about_blank))
        {
            navigate_request::<E>(cx, from, target, request, false)?;
        }
        if features.noopener && !reserved(name) {
            return Ok(cx.make_null());
        }
        view_from::<E>(cx, from, target)
    }
}

pub(super) fn close<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    from: RealmId,
    target: RealmId,
) -> Result<E::Value, E::Error> {
    let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return Ok(cx.undefined());
    };
    let host_window = {
        let mut a = agent.borrow_mut();
        let frames = &mut a.frames;
        if !frames.is_live(target) || !frames.is_live(from) {
            return Ok(cx.undefined());
        }
        let host = frames.top_realm();
        if target == host {
            let single = frames
                .context_of(target)
                .and_then(|id| frames.tree.as_ref()?.get(id))
                .map_or_else(
                    || {
                        frames
                            .bare_histories
                            .get(&target)
                            .is_none_or(|h| h.len() == 1)
                    },
                    |ctx| ctx.history().len() == 1,
                );
            if single
                && (from == target
                    || frames.root_of(from) == target
                    || frames.opener(from) == Some(target))
            {
                frames.windows.host_close = true;
            }
            return Ok(cx.undefined());
        }
        if !frames.opened(target)
            || !(frames.root_of(from) == target
                || frames.opener(target) == Some(from)
                || frames.opener(from) == Some(target)
                || frames.same_origin(from, target))
        {
            return Ok(cx.undefined());
        }
        if frames.windows.closing.contains(&target) {
            return Ok(cx.undefined());
        }
        frames.windows.closing.push_back(target);
        host
    };
    queue_frame_step::<E>(cx, &agent, host_window, "closeWindow")?;
    Ok(cx.undefined())
}

pub(super) struct Finalize;
impl<E: ScriptEngine> NativeFn<E> for Finalize {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
            return Ok(cx.undefined());
        };
        let target = agent.borrow().frames.windows.closing.front().copied();
        let Some(target) = target else {
            return Ok(cx.undefined());
        };
        if agent.borrow().frames.opened(target) {
            agent.borrow_mut().frames.windows.unloading += 1;
            let group = agent.borrow().frames.realm_tree(target);
            for realm in group {
                let _ = crate::dom::adoption::call_hook::<E>(cx, realm, "beforeClose", Vec::new());
            }
            agent.borrow_mut().frames.windows.unloading -= 1;
            notify_navigation_unload::<E>(cx, &agent, target);
            agent.borrow_mut().frames.detach_subtree(target);
        }
        agent.borrow_mut().frames.windows.closing.pop_front();
        run_pending_teardown::<E>(cx, &agent)?;
        Ok(cx.undefined())
    }
}

pub(super) struct Close;
impl<E: ScriptEngine> NativeFn<E> for Close {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let from = cx.caller_realm();
        let target = cx.current_realm();
        close::<E>(cx, from, target)
    }
}

fn site(origin: &Origin) -> Option<(&str, &str)> {
    let Origin::Tuple { scheme, host, .. } = origin else {
        return None;
    };
    let name = if host.parse::<std::net::Ipv4Addr>().is_ok() || host.starts_with('[') {
        host.as_str()
    } else {
        psl::domain_str(host).unwrap_or(host)
    };
    Some((scheme, name))
}

pub(super) fn local_site(frames: &FrameState, url: &str) -> bool {
    let Some(owner) = frames.origin_in_tree(frames.top_realm()).and_then(site) else {
        return false;
    };
    Some(owner) == site(&Origin::of_url(url, 0))
}

impl crate::HostState {
    pub fn active_focus(&self) -> Option<NodeId> {
        self.focused_node.filter(|&id| {
            genet_events::focus::FocusScope::new(&self.dom, self.dom.document()).available(id)
        })
    }
}
