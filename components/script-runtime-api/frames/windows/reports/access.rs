use super::*;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Relation {
    ToOpener,
    FromOpener,
    ToOpened,
    FromOpened,
    ToOther,
    FromOther,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Access {
    pub relation: Relation,
    pub property: String,
    pub other: Option<String>,
    pub initial: Option<String>,
    pub referrer: String,
}

impl Access {
    pub(super) fn json(&self) -> Value {
        use Relation::*;
        let mut body = json!({"type":"access-to-opener","property":self.property});
        match self.relation {
            ToOpener | FromOpener => {
                body["openerURL"] = json!(self.other);
                body["referrer"] = json!(self.referrer);
            },
            ToOpened | FromOpened => {
                body["openedWindowURL"] = json!(self.other);
                body["openedWindowInitialURL"] = json!(self.initial);
            },
            ToOther | FromOther => body["otherURL"] = json!(self.other),
        }
        if matches!(self.relation, ToOpener | ToOpened | ToOther) {
            body["sourceFile"] = Value::Null;
            body["lineNumber"] = Value::Null;
            body["columnNumber"] = Value::Null;
        }
        body
    }
}

#[derive(Default)]
pub(crate) struct Tracking {
    groups: RefCell<BTreeMap<BrowsingContextId, Rc<()>>>,
    initial: BTreeMap<BrowsingContextId, (Origin, String)>,
}

impl Tracking {
    pub(crate) fn open(
        &mut self,
        id: BrowsingContextId,
        owner: Option<BrowsingContextId>,
        origin: Option<Origin>,
        address: &str,
    ) {
        if let Some(owner) = owner {
            let groups = self.groups.get_mut();
            let token = groups.entry(owner).or_default().clone();
            groups.insert(id, token);
        }
        if let Some(origin) = origin {
            self.initial.insert(id, (origin, address.to_owned()));
        }
    }

    pub(crate) fn remove(&mut self, id: BrowsingContextId) {
        self.groups.get_mut().remove(&id);
        self.initial.remove(&id);
    }

    pub(super) fn switch(&self, id: BrowsingContextId) {
        self.groups.borrow_mut().insert(id, Rc::new(()));
    }

    fn separated(&self, x: BrowsingContextId, y: BrowsingContextId) -> bool {
        let groups = self.groups.borrow();
        match (groups.get(&x), groups.get(&y)) {
            (Some(a), Some(b)) => !Rc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        }
    }
}

fn eligible(f: &FrameState, mut realm: RealmId) -> Option<(RealmId, BrowsingContextId)> {
    let top = f.root_of(realm);
    loop {
        if !f.document_is_active(realm) || !f.same_origin(realm, top) {
            return None;
        }
        if realm == top {
            return Some((top, f.context_of(top)?));
        }
        realm = f.records.get(&realm)?.parent;
    }
}

fn includes(f: &FrameState, mut realm: RealmId, ancestor: Option<RealmId>) -> bool {
    while Some(realm) != ancestor {
        let Some(parent) = f.records.get(&realm) else {
            return false;
        };
        realm = parent.parent;
    }
    true
}

pub(crate) fn property(a: &crate::AgentState, from: RealmId, target: RealmId, name: &str) {
    if !matches!(
        name,
        "window"
            | "self"
            | "location"
            | "close"
            | "closed"
            | "focus"
            | "blur"
            | "frames"
            | "length"
            | "top"
            | "opener"
            | "parent"
            | "postMessage"
    ) {
        return;
    }
    let f = &a.frames;
    let Some((x, first)) = eligible(f, from) else {
        return;
    };
    let Some((y, second)) = eligible(f, target) else {
        return;
    };
    if !f.windows.tracking.separated(first, second)
        || !f.tree.as_ref().is_some_and(|t| t.same_group(first, second))
    {
        return;
    }
    use Relation::*;
    let (outgoing, incoming) = if includes(f, from, f.opener(y)) {
        (ToOpened, FromOpener)
    } else if includes(f, target, f.opener(x)) {
        (ToOpener, FromOpened)
    } else {
        (ToOther, FromOther)
    };
    for (top, viewer, other, id, relation) in [
        (x, from, target, second, outgoing),
        (y, target, from, first, incoming),
    ] {
        let policy = active_policy(a, top);
        if policy.report_endpoint.is_none() {
            continue;
        }
        let Some(tree) = f.tree.as_ref() else {
            continue;
        };
        let Some(page) = f.context_of(viewer).and_then(|v| tree.get(v)) else {
            continue;
        };
        let Some(peer) = f.context_of(other).and_then(|v| tree.get(v)) else {
            continue;
        };
        let Some(host) = a.hosts.get(&top) else {
            continue;
        };
        let h = host.borrow();
        let initial = if matches!(relation, ToOpened | FromOpened) {
            f.windows
                .tracking
                .initial
                .get(&id)
                .filter(|(creator, _)| creator.is_same_origin(&page.document().origin))
                .and_then(|(_, url)| sanitized(url))
        } else {
            None
        };
        let access = Access {
            relation,
            property: name.into(),
            other: if f.same_origin(viewer, other) {
                sanitized(&peer.document().url)
            } else {
                None
            },
            initial,
            referrer: if matches!(relation, ToOpener | FromOpener) {
                sanitized(&h.document_referrer).unwrap_or_default()
            } else {
                String::new()
            },
        };
        let headers = h.document_response_headers.clone();
        drop(h);
        emit(
            &|report| delivery::deliver(a, top, &headers, report),
            &policy,
            ReportDisposition::Reporting,
            &page.document().url,
            OpenerReportBody::Access(access),
        );
    }
}
