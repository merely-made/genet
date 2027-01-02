use super::*;

#[derive(Default, Clone, PartialEq)]
pub(super) struct Tree {
    pub(super) viewer: RealmId,
    pub(super) rows: Vec<(ContextKey, Option<ContextKey>, String)>,
}

impl Tree {
    pub(super) fn encode(&self) -> String {
        serde_json::to_string(&self.rows).expect("frame names and identifiers")
    }
}

impl FrameState {
    pub(super) fn snapshot(&self, viewer: RealmId, root: RealmId) -> Tree {
        let mut copy = Tree {
            viewer,
            ..Tree::default()
        };
        let Some(tree) = self.tree.as_ref() else {
            return copy;
        };
        let Some(id) = self.context_of(root) else {
            return copy;
        };
        let mut stack = vec![(id, None)];
        while let Some((id, parent)) = stack.pop() {
            let Some(realm) = self.realm_of(id) else {
                continue;
            };
            let key = self.context_keys.get(&realm).copied().unwrap_or(realm);
            let Some(slot) = tree.get(id) else { continue };
            copy.rows.push((key, parent, slot.name().into()));
            stack.extend(slot.children().iter().rev().map(|id| (*id, Some(key))));
        }
        copy
    }
}

pub(crate) fn child<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    viewer: RealmId,
    target: RealmId,
    name: &str,
) -> Result<E::Value, E::Error> {
    let Some(agent) = host::<E>(cx).and_then(|h| h.borrow().agent.upgrade()) else {
        return Ok(cx.make_null());
    };
    let hook = {
        let a = agent.borrow();
        if a.frames.opener(target) != Some(viewer) {
            return Ok(cx.make_null());
        }
        a.task_hooks.get(&(viewer, "__remoteEvent")).cloned()
    };
    let Some(hook) = hook.as_ref().and_then(|v| v.downcast_ref::<E::Value>()) else {
        return Ok(cx.make_null());
    };
    let args = [
        cx.make_string("child")?,
        cx.make_string(&target.to_string())?,
        cx.make_string(name)?,
        view_from::<E>(cx, viewer, target)?,
    ];
    invoke::<E>(cx, hook, &args)
}

impl<E: ScriptEngine> Runtime<E> {
    pub(super) fn connect_guest(
        &mut self,
        remote: &mut Self,
        realm: RealmId,
        top: RealmId,
        opener: Option<RealmId>,
    ) -> Result<(), E::Error> {
        let tree = opener.map(|opener| self.agent.borrow().frames.snapshot(opener, opener));
        let change = {
            let frames = &mut remote.agent.borrow_mut().frames;
            let slot = frames.routes.guests.get_mut(&realm).expect("mounted guest");
            if slot.opener_tree == tree {
                return Ok(());
            }
            let previous = slot.opener_tree.take();
            slot.opener_tree = tree;
            slot.opener_tree.as_ref().map(|copy| {
                (
                    if previous.is_some() {
                        "tree"
                    } else {
                        "connect"
                    },
                    copy.encode(),
                )
            })
        };
        match change {
            Some((mode, copy)) => remote.guest_event(top, &[mode, "", &copy])?,
            None => remote.guest_event(top, &["disconnect"])?,
        }
        Ok(())
    }

    pub(super) fn reflect_guest(
        &mut self,
        remote: &Self,
        realm: RealmId,
        top: RealmId,
        opener: Option<RealmId>,
    ) -> Result<(), E::Error> {
        let update = {
            let guest = remote.agent.borrow();
            let local = &mut self.agent.borrow_mut().frames;
            let copy = guest.frames.snapshot(opener.unwrap_or_default(), top);
            if let Some(slot) = local
                .context_of(realm)
                .and_then(|id| local.tree.as_mut()?.get_mut(id))
            {
                if let Some((_, _, name)) =
                    copy.rows.first().filter(|(_, _, name)| name != slot.name())
                {
                    slot.set_name(name);
                }
            }
            let trees = &mut local.routes.remote_trees;
            if opener.is_none() || trees.get(&realm) == Some(&copy) {
                return Ok(());
            }
            let encoded = copy.encode();
            local
                .routes
                .viewers
                .entry(realm)
                .or_default()
                .insert(copy.viewer);
            trees.insert(realm, copy);
            encoded
        };
        if let Some(viewer) = opener {
            self.guest_event(viewer, &["tree", &realm.to_string(), &update])?;
        }
        Ok(())
    }
}

impl FrameState {
    fn within(&self, mut realm: RealmId, root: RealmId) -> bool {
        while realm != root {
            let Some(parent) = self.records.get(&realm) else {
                return false;
            };
            realm = parent.parent;
        }
        true
    }

    pub(super) fn from_opener(&self, sender: RealmId, target: RealmId) -> bool {
        self.opener(target)
            .is_some_and(|root| self.within(sender, root))
    }

    pub(super) fn frame_key(&self, realm: RealmId) -> ContextKey {
        self.context_keys.get(&realm).copied().unwrap_or(realm)
    }

    fn recipient(&self, root: RealmId, key: Option<ContextKey>) -> Option<RealmId> {
        let Some(key) = key else { return Some(root) };
        let realm = self.context_realms.get(&key).copied().unwrap_or(key);
        (self.within(realm, root) && self.window_open(realm) && self.frame_key(realm) == key)
            .then_some(realm)
    }
}

pub(super) fn frame_action<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
) -> Result<E::Value, E::Error> {
    let sender = cx.current_realm();
    let route = text::<E>(cx, 1)?;
    let Ok(id) = text::<E>(cx, 2)?.parse::<ContextKey>() else {
        return Ok(cx.undefined());
    };
    let verb = text::<E>(cx, 3)?;
    if verb != "post" {
        return Ok(cx.undefined());
    }
    let data = text::<E>(cx, 4)?;
    let target = text::<E>(cx, 5)?;
    let frames = &mut agent.borrow_mut().frames;
    let packet = Packet {
        origin: frames.origin(sender),
        data,
        target,
        recipient: Some(id),
        sender: Some(frames.frame_key(sender)),
    };
    if route.is_empty() {
        if let Some(owner) = frames.guest_owner(frames.root_of(sender)) {
            if let Some(guest) = frames.routes.guests.get_mut(&owner) {
                guest.replies.push_back(Reply::Message(packet));
            }
        }
    } else if let Ok(owner) = route.parse::<RealmId>() {
        if frames.from_opener(sender, owner) {
            if let Some(mailbox) = frames.routes.to_page.get_mut(&owner) {
                mailbox.push_back(packet);
            }
        }
    }
    Ok(cx.undefined())
}

impl<E: ScriptEngine> Runtime<E> {
    pub(super) fn deliver(
        &mut self,
        root: RealmId,
        route: Option<RealmId>,
        source: &FrameState,
        sender: RealmId,
        packet: Packet,
    ) -> Result<usize, E::Error> {
        let Some(to) = self.agent.borrow().frames.recipient(root, packet.recipient) else {
            return Ok(0);
        };
        if !packet.accepts(&self.agent.borrow().frames.origin(to)) {
            return Ok(0);
        }
        let Some(from) = source.recipient(sender, packet.sender) else {
            return Ok(0);
        };
        if source.origin(from) != packet.origin {
            return Ok(0);
        }
        let key = route.map(|id| id.to_string()).unwrap_or_default();
        if from == sender && to == root {
            self.guest_event(to, &["message", &key, &packet.origin, &packet.data])?;
        } else {
            if let Some(owner) = route {
                self.agent
                    .borrow_mut()
                    .frames
                    .routes
                    .viewers
                    .entry(owner)
                    .or_default()
                    .insert(to);
            }
            let snapshot = source.snapshot(to, sender);
            self.guest_event(
                to,
                &[
                    "frameMessage",
                    &key,
                    &packet.origin,
                    &packet.data,
                    &source.frame_key(from).to_string(),
                    &snapshot.encode(),
                ],
            )?;
        }
        Ok(1)
    }
}
