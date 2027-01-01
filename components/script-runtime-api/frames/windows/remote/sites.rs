use super::*;

pub(super) struct Guest {
    context: BrowsingContextId,
    pub(super) opener_tree: Option<tree::Tree>,
    pub(super) replies: VecDeque<Reply>,
}

pub(super) struct Mount {
    owner: RealmId,
    context: ActiveDocument,
    name: String,
    window: WindowId,
    document: Document,
    seams: HostSeams,
    viewport: (f32, f32),
}

impl FrameState {
    pub(crate) fn guest_realm(&self, owner: RealmId) -> Option<RealmId> {
        self.realm_of(self.routes.guests.get(&owner)?.context)
    }

    pub(super) fn guest_owner(&self, realm: RealmId) -> Option<RealmId> {
        let context = self.context_of(realm)?;
        self.routes
            .guests
            .iter()
            .find_map(|(&owner, slot)| (slot.context == context).then_some(owner))
    }

    fn share_site_agent(&self, a: RealmId, b: RealmId) -> bool {
        let (Some(tree), Some(x), Some(y)) = (&self.tree, self.context_of(a), self.context_of(b))
        else {
            return false;
        };
        let left = self.origin_in_tree(a).and_then(site);
        left.is_some() && left == self.origin_in_tree(b).and_then(site) && tree.same_group(x, y)
    }
}

pub(super) fn mount<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
) -> Result<(), E::Error> {
    let (entry, context) = {
        let frames = &mut agent.borrow_mut().frames;
        if cx.current_realm() != frames.top_realm() {
            return Ok(());
        }
        let Some(entry) = frames.routes.mount.take() else {
            return Ok(());
        };
        let tree = frames.tree.as_mut().expect("site agent");
        let Some(id) = tree.create_window(tree.top(), &entry.name, false, false) else {
            return Err(cx.error("cannot create site window"));
        };
        tree.disown(id);
        tree.get_mut(id).unwrap().navigate(entry.context.clone());
        frames.windows.storage.insert(id, entry.window);
        (entry, id)
    };
    let plan = DocumentPlan {
        document_referrer: entry.document.referrer,
        encoding: DocumentEncoding::default(),
        format: DocumentFormat::default(),
        decode_options: host::<E>(cx).unwrap().borrow().dom.html_decode_options(),
        container: None,
        reuse_host: None,
        context,
        key: None,
        document_url: entry.document.url,
        about_base_url: None,
        source: Some(entry.document.source),
        scripts: true,
        lazy: false,
        initial_blank: false,
        referrer_policy: String::new(),
        response_headers: entry.document.headers,
        viewport_size: entry.viewport,
        seams: entry.seams,
    };
    if let Err(error) = open_document_realm::<E>(cx, agent, plan) {
        let frames = &mut agent.borrow_mut().frames;
        frames.windows.storage.remove(&context);
        frames.tree.as_mut().unwrap().discard(context);
        return Err(cx.error(&error.to_string()));
    }
    agent.borrow_mut().frames.routes.guests.insert(
        entry.owner,
        Guest {
            context,
            opener_tree: None,
            replies: VecDeque::new(),
        },
    );
    Ok(())
}

impl<E: ScriptEngine> Runtime<E> {
    pub(crate) fn fetch_site(&self, id: u64) -> Option<Rc<RefCell<Self>>> {
        if self.agent.borrow().fetch_realms.contains_key(&id) {
            return None;
        }
        self.site_agents().find_map(|page| {
            let remote = page.borrow();
            if remote.agent.borrow().fetch_realms.contains_key(&id) {
                Some(page.clone())
            } else {
                remote.fetch_site(id)
            }
        })
    }

    pub fn remote_agent_count(&self) -> usize {
        self.site_agents().count()
    }

    pub(super) fn has_live_windows(&self) -> bool {
        self.agent.borrow().frames.opened_roots().next().is_some()
            || !self.surviving_agents.is_empty()
    }

    pub(super) fn guest_event(&mut self, realm: RealmId, args: &[&str]) -> Result<(), E::Error> {
        self.call_task(realm, "__remoteEvent", args)
            .map_err(|e| self.engine_error(&e.to_string()))?;
        Ok(())
    }

    pub(super) fn spawn_page(
        &mut self,
        realm: RealmId,
        document: Document,
    ) -> Result<(), E::Error> {
        let (entry, storage, existing) = {
            let a = self.agent.borrow();
            let Some(host) = a.hosts.get(&realm) else {
                return Ok(());
            };
            let Some(context) = a
                .frames
                .context_of(realm)
                .and_then(|id| a.frames.tree.as_ref()?.get(id))
            else {
                return Ok(());
            };
            let source = host.borrow();
            let entry = Mount {
                owner: realm,
                context: context.document().clone(),
                name: context.name().into(),
                window: a.frames.storage_window(realm, a.window),
                document,
                viewport: source.viewport_size,
                seams: HostSeams {
                    fetch: source.fetch.clone(),
                    script_loader: source.script_loader.clone(),
                    websocket: source.websocket.clone(),
                    webrtc_factory: source.webrtc_factory.clone(),
                    worker_wake: source.worker_wake.clone(),
                    secure_context: source.secure_context,
                },
            };
            let existing = self.remote_pages.iter().find_map(|(&other, agent)| {
                a.frames
                    .share_site_agent(realm, other)
                    .then(|| agent.clone())
            });
            (entry, a.page_storage.clone(), existing)
        };
        let handle = if let Some(shared) = existing {
            shared
        } else {
            let mut remote = Runtime::<E>::new()?;
            remote.set_page_storage(storage, WindowId::next());
            remote.set_worker_policy(self.host.borrow().worker_policy);
            #[cfg(not(target_arch = "wasm32"))]
            {
                remote.host.borrow_mut().worker_process_launcher =
                    self.host.borrow().worker_process_launcher.clone();
            }
            remote.set_base_url(&entry.document.url)?;
            {
                let mut a = remote.agent.borrow_mut();
                a.frames.initialize(&entry.document.url);
                a.frames.routes.guest = true;
                let parent = self.agent.borrow();
                a.fetch_serial = parent.fetch_serial.clone();
                a.modules.steps = parent.modules.steps.clone();
                a.frames.windows.report = parent.frames.windows.report.clone();
                a.frames.windows.created = parent.frames.windows.created.clone();
                if parent.frames.windows.created.is_none() {
                    a.frames.windows.policy = parent.frames.windows.policy.clone();
                }
            }
            Rc::new(RefCell::new(remote))
        };
        {
            let mut remote = handle.borrow_mut();
            remote.agent.borrow_mut().frames.routes.mount = Some(entry);
            remote.call_task_top("__remoteEvent", &["mount"])?;
            let opener = self.agent.borrow().frames.opener(realm);
            let local = remote
                .agent
                .borrow()
                .frames
                .guest_realm(realm)
                .expect("mounted guest");
            self.connect_guest(&mut remote, realm, local, opener)?;
        }
        self.remote_pages.insert(realm, handle);
        Ok(())
    }

    pub(super) fn remove_guest(&mut self, owner: RealmId) -> Result<(), E::Error> {
        let retire = {
            let frames = &mut self.agent.borrow_mut().frames;
            let realm = frames.guest_realm(owner);
            let Some(guest) = frames.routes.guests.remove(&owner) else {
                return Ok(());
            };
            let retire = realm.is_some_and(|realm| frames.detach_subtree(realm));
            frames.windows.storage.remove(&guest.context);
            retire
        };
        if retire {
            self.call_task_top("__queueFrameStep", &["teardown"])?;
        }
        Ok(())
    }
}
