use super::*;
use genet_scripted::LiveryScriptedDocument;
use script_engine_api::ScriptEngine;
use std::cell::RefCell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

pub(super) struct Owner<E: ScriptEngine> {
    document: Option<LiveryScriptedDocument<E>>,
    pub(super) group: Rc<RefCell<Group<E>>>,
}

pub(super) struct Group<E: ScriptEngine> {
    document: Option<LiveryScriptedDocument<E>>,
    retiring: bool,
    last: Option<f64>,
}

impl<E: ScriptEngine> From<LiveryScriptedDocument<E>> for Owner<E> {
    fn from(doc: LiveryScriptedDocument<E>) -> Self {
        Self {
            document: Some(doc),
            group: Rc::new(RefCell::new(Group {
                document: None,
                retiring: false,
                last: None,
            })),
        }
    }
}

impl<E: ScriptEngine> Deref for Owner<E> {
    type Target = LiveryScriptedDocument<E>;
    fn deref(&self) -> &Self::Target {
        self.document.as_ref().expect("live opener")
    }
}

impl<E: ScriptEngine> DerefMut for Owner<E> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.document.as_mut().expect("live opener")
    }
}

impl<E: ScriptEngine> Drop for Owner<E> {
    fn drop(&mut self) {
        if Rc::strong_count(&self.group) > 1 {
            let group = &mut *self.group.borrow_mut();
            group.retiring = true;
            group.document = self.document.take();
        }
    }
}

impl<E: ScriptEngine> Group<E> {
    pub(super) fn pump(&mut self, now: f64) {
        let Some(doc) = self.document.as_mut() else {
            return;
        };
        if self.retiring {
            self.retiring = false;
            if doc.retire_opener().is_err() {
                self.document = None;
                return;
            }
        }
        if self.last != Some(now) {
            self.last = Some(now);
            doc.pump(now);
        }
    }
    pub(super) fn pending(&mut self) -> SessionPendingWork {
        if self.retiring {
            return SessionPendingWork {
                external: true,
                ..Default::default()
            };
        }
        let Some(doc) = self.document.as_mut() else {
            return SessionPendingWork::default();
        };
        SessionPendingWork {
            timer: doc
                .next_wake_delay()
                .filter(|d| d.is_finite())
                .map(|d| Duration::from_secs_f64(d.max(0.) / 1000.)),
            external: doc.has_external_work(),
            microtasks: false,
        }
    }
}
