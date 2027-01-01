use super::*;
use std::collections::VecDeque;
use std::rc::Weak;

type Decision = dyn Fn(&WindowRequest) -> WindowAnswer;

#[derive(Default)]
pub(super) struct Admissions {
    policies: BTreeMap<WindowId, Weak<Decision>>,
    pending: VecDeque<(WindowId, WindowId, WindowRequest)>,
}

impl Admissions {
    pub(super) fn push(&mut self, from: WindowId, id: WindowId, request: WindowRequest) {
        self.pending.push_back((from, id, request));
    }
}

pub(super) fn policy(a: &crate::AgentState, from: RealmId) -> (WindowId, Option<Policy>) {
    let source = a.frames.storage_window(from, a.window);
    let windows = &a.frames.windows;
    if let Some(group) = windows.created.as_ref().filter(|_| source != a.window) {
        return (
            source,
            group.borrow().policies.get(&source).and_then(Weak::upgrade),
        );
    }
    (source, windows.policy.clone())
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub fn collect_opened_windows(&mut self) {
        self.agent
            .borrow_mut()
            .frames
            .windows
            .created
            .get_or_insert_with(Default::default);
    }

    pub fn take_window_admission(&mut self) -> Option<(Option<WindowId>, WindowId, WindowRequest)> {
        let a = self.agent.borrow();
        let (source, id, request) = a
            .frames
            .windows
            .created
            .as_ref()?
            .borrow_mut()
            .pending
            .pop_front()?;
        Some(((source != a.window).then_some(source), id, request))
    }

    pub fn take_opened_window(&mut self) -> Option<(WindowId, WindowRequest)> {
        self.take_window_admission()
            .map(|(_, id, request)| (id, request))
    }

    pub fn register_window_policy(&self, id: WindowId, policy: &Rc<Decision>) {
        let a = self.agent.borrow();
        if let Some(shared) = &a.frames.windows.created {
            let mut group = shared.borrow_mut();
            group.policies.retain(|_, p| p.strong_count() != 0);
            group.policies.insert(id, Rc::downgrade(policy));
        }
    }

    pub(super) fn window_agent(&self, id: WindowId) -> Option<Rc<RefCell<Self>>> {
        self.site_agents().find_map(|site| {
            let remote = site.borrow();
            if remote.window_realm(id).is_some() {
                Some(site.clone())
            } else {
                remote.window_agent(id)
            }
        })
    }

    pub fn retire_host_window(&mut self) -> Result<(), E::Error> {
        let old = self.top_realm();
        self.open_top_realm()?;
        let replacement = self.top_realm();
        {
            let mut a = self.agent.borrow_mut();
            let frames = &mut a.frames;
            frames.windows.policy = None;
            let Some(root) = frames.context_of(old) else {
                return Ok(());
            };
            let descendants = frames.realm_tree(old);
            let disconnect: Vec<_> = frames
                .opened_roots()
                .filter(|&w| frames.opener(w).is_some_and(|r| descendants.contains(&r)))
                .filter_map(|w| frames.context_of(w))
                .collect();
            if let Some(tree) = &mut frames.tree {
                for id in disconnect {
                    tree.disown(id);
                }
                if let Some(ctx) = tree.get_mut(root) {
                    ctx.set_name("");
                }
            }
            frames.detach_document_tree(old, Some(root));
            frames.contexts.insert(replacement, root);
        }
        self.call_task_top("__runFrameTeardown", &[])?;
        self.disconnect_retired_opener()
    }
}
