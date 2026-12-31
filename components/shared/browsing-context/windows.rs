use super::*;

#[derive(Clone, Debug)]
pub(super) struct Opened {
    opener: Option<BrowsingContextId>,
    group: u64,
    popup: bool,
}

impl BrowsingContextTree {
    pub fn create_window(
        &mut self,
        source: BrowsingContextId,
        name: &str,
        noopener: bool,
        popup: bool,
    ) -> Option<BrowsingContextId> {
        let context = self.get(source)?;
        if context.sandbox.contains(SandboxFlags::POPUPS) {
            return None;
        }
        let group = self.group_of(source)?;
        let sandbox = if context.sandbox.contains(SandboxFlags::PROPAGATE) {
            context.sandbox
        } else {
            SandboxFlags::NONE
        };
        let origin = if sandbox.contains(SandboxFlags::ORIGIN) {
            self.mint_opaque_origin()
        } else {
            context.document.origin.clone()
        };
        let id = self.insert(BrowsingContext {
            id: source,
            parent: None,
            children: Vec::new(),
            container: None,
            name: name.to_owned(),
            document: ActiveDocument::initial_about_blank(origin),
            history: SessionHistory::new(HistoryEntry::for_url("about:blank")),
            sandbox,
            allow: String::new(),
            loading: FrameLoading::Eager,
            document_serial: 0,
        });
        let group = if noopener {
            self.allocate_group()
        } else {
            group
        };
        self.opened.insert(
            id,
            Opened {
                opener: (!noopener).then_some(source),
                group,
                popup,
            },
        );
        Some(id)
    }

    pub fn find_target(
        &self,
        source: BrowsingContextId,
        name: &str,
        mut active: impl FnMut(BrowsingContextId) -> bool,
    ) -> Option<BrowsingContextId> {
        let mut pending = Vec::new();
        let mut search = |root, skip, local| {
            pending.push(root);
            while let Some(id) = pending.pop() {
                let context = self.get(id)?;
                if context.name == name && (local || self.familiar(source, id)) && active(id) {
                    return Some(id);
                }
                pending.extend(
                    context
                        .children
                        .iter()
                        .rev()
                        .copied()
                        .filter(|&child| Some(child) != skip),
                );
            }
            None
        };
        let mut root = source;
        let mut skip = None;
        loop {
            if let Some(target) = search(root, skip, true) {
                return Some(target);
            }
            let Some(parent) = self.get(root)?.parent else {
                break;
            };
            skip = Some(root);
            root = parent;
        }
        let group = self.group_of(root)?;
        std::iter::once((self.top(), self.host_group))
            .chain(self.opened.iter().map(|(&id, window)| (id, window.group)))
            .filter(|&(id, other)| id != root && group == other)
            .find_map(|(id, _)| search(id, None, false))
    }

    fn familiar(&self, source: BrowsingContextId, mut target: BrowsingContextId) -> bool {
        loop {
            if self.top_of(source) == Some(target) {
                return true;
            }
            let mut ancestor = Some(target);
            while let Some(id) = ancestor {
                if self.is_same_origin(source, id) {
                    return true;
                }
                ancestor = self.get(id).and_then(BrowsingContext::parent);
            }
            let Some(opener) = self.opener_of(target) else {
                return false;
            };
            target = opener;
        }
    }

    fn group_of(&self, id: BrowsingContextId) -> Option<u64> {
        let root = self.top_of(id)?;
        Some(
            self.opened
                .get(&root)
                .map_or(self.host_group, |window| window.group),
        )
    }

    fn allocate_group(&mut self) -> u64 {
        let group = self.next_group;
        self.next_group += 1;
        group
    }

    pub fn switch_group(&mut self, root: BrowsingContextId) {
        if self.top_of(root) != Some(root) {
            return;
        }
        let group = self.allocate_group();
        if let Some(window) = self.opened.get_mut(&root) {
            window.opener = None;
            window.group = group;
        } else {
            self.host_group = group;
        }
        for window in self.opened.values_mut() {
            if window.opener == Some(root) {
                window.opener = None;
            }
        }
        self.get_mut(root).expect("active root").set_name("");
    }

    pub fn has_group_peer(&self, root: BrowsingContextId) -> bool {
        std::iter::once(self.top())
            .chain(self.opened.keys().copied())
            .any(|id| id != root && self.same_group(root, id))
    }

    pub fn same_group(&self, a: BrowsingContextId, b: BrowsingContextId) -> bool {
        self.group_of(a)
            .is_some_and(|g| Some(g) == self.group_of(b))
    }

    pub fn opener_of(&self, id: BrowsingContextId) -> Option<BrowsingContextId> {
        self.opened
            .get(&id)?
            .opener
            .filter(|id| self.get(*id).is_some())
    }

    pub fn disown(&mut self, id: BrowsingContextId) {
        if let Some(window) = self.opened.get_mut(&id) {
            window.opener = None;
        }
    }

    pub fn is_opened(&self, id: BrowsingContextId) -> bool {
        self.opened.contains_key(&id)
    }

    pub fn is_popup(&self, id: BrowsingContextId) -> bool {
        self.top_of(id)
            .and_then(|root| self.opened.get(&root))
            .is_some_and(|w| w.popup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_search_climbs_without_revisiting_a_frame() {
        let mut tree = BrowsingContextTree::new("https://news.example/");
        let host = tree.top();
        tree.get_mut(host).unwrap().set_name("same");
        let mut chain = vec![host];
        let attrs = FrameAttributes {
            name: Some("same".into()),
            ..Default::default()
        };
        for i in 1..=1024 {
            let parent = *chain.last().unwrap();
            chain.push(tree.create_child(parent, i, &attrs).unwrap());
        }
        let caller = *chain.last().unwrap();
        let mut seen = Vec::new();
        assert_eq!(
            tree.find_target(caller, "same", |id| {
                seen.push(id);
                false
            }),
            None
        );
        assert_eq!(seen, chain.into_iter().rev().collect::<Vec<_>>());
    }

    #[test]
    fn other_windows_follow_creation_order_and_require_familiarity() {
        let mut tree = BrowsingContextTree::new("https://news.example/");
        let host = tree.top();
        let first = tree.create_window(host, "same", false, false).unwrap();
        let next = tree.create_window(host, "same", false, false).unwrap();
        tree.discard(first);
        let last = tree.create_window(host, "same", false, false).unwrap();
        assert_eq!(first.slot(), last.slot());
        let lookup = |tree: &BrowsingContextTree| tree.find_target(host, "same", |_| true);
        assert_eq!(lookup(&tree), Some(next));
        tree.get_mut(next).unwrap().document.origin = Origin::of_url("https://other.example/", 1);
        assert_eq!(lookup(&tree), Some(next));
        tree.disown(next);
        assert_eq!(lookup(&tree), Some(last));
        tree.switch_group(last);
        tree.get_mut(last).unwrap().set_name("same");
        assert_eq!(lookup(&tree), None);
    }

    #[test]
    fn opened_roots_have_separate_frame_trees_and_stable_group_membership() {
        let mut tree = BrowsingContextTree::new("https://news.example/");
        let host = tree.top();
        let child = tree.create_window(host, "report", false, true).unwrap();
        let inner = tree
            .create_child(child, 1, &FrameAttributes::default())
            .unwrap();
        let independent = tree.create_window(host, "report", true, false).unwrap();
        assert_eq!(tree.top_of(inner), Some(child));
        assert!(tree.frames_of(host).is_empty());
        assert_eq!(tree.opener_of(child), Some(host));
        assert!(tree.is_same_origin(child, host));
        assert_eq!(tree.opener_of(independent), None);
        assert!(tree.same_group(inner, host));
        assert!(!tree.same_group(inner, independent));
        assert!(tree.is_popup(inner));
        tree.disown(child);
        assert_eq!(tree.opener_of(child), None);
        assert!(tree.same_group(child, host));
        assert_eq!(tree.discard(child), vec![inner, child]);
        assert!(tree.get(host).is_some());
        assert!(tree.get(independent).is_some());
    }

    #[test]
    fn popup_permission_and_sandbox_propagation_are_independent() {
        let mut tree = BrowsingContextTree::new("https://news.example/");
        for (flags, allowed, inherited) in [
            ("allow-scripts", false, false),
            ("allow-popups", true, true),
            ("allow-popups-to-escape-sandbox", false, false),
            ("allow-popups allow-popups-to-escape-sandbox", true, false),
        ] {
            let frame = tree
                .create_child(
                    tree.top(),
                    1,
                    &FrameAttributes {
                        sandbox: Some(flags.into()),
                        ..Default::default()
                    },
                )
                .unwrap();
            let opened = tree.create_window(frame, "", false, false);
            assert_eq!(opened.is_some(), allowed);
            if let Some(id) = opened {
                assert_eq!(
                    tree.get(id)
                        .unwrap()
                        .sandbox()
                        .contains(SandboxFlags::SCRIPTS),
                    inherited
                );
            }
        }
    }
}
