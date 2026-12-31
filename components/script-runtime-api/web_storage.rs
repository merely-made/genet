use std::collections::VecDeque;

use genet_page_storage::{Areas, Change, DocumentId, Kind, PageStorage, WindowId};
use script_engine_api::{CallCx, NativeFn, RealmId, ScriptEngine};

use crate::SharedHost;
use crate::dom::adoption::current_host;
use crate::indexeddb::storage_key_of;

#[derive(Default)]
pub(crate) struct StorageHost {
    looked_up_for: Option<Option<String>>,
    entered: Option<Entered>,
    news: VecDeque<Change>,
}

struct Entered {
    areas: Areas,
    document: DocumentId,
    key: String,
}

impl Drop for Entered {
    fn drop(&mut self) {
        self.areas.leave(self.document);
    }
}

fn look_up(host: &SharedHost, realm: RealmId) {
    let key = storage_key_of(host, realm);
    let mut state = host.borrow_mut();
    let state = &mut *state;
    state.storage.looked_up_for = Some(state.base_url.clone());
    if state.storage.entered.as_ref().map(|entered| &entered.key) == key.as_ref() {
        return;
    }
    state.storage = StorageHost {
        looked_up_for: state.storage.looked_up_for.take(),
        ..StorageHost::default()
    };
    let (Some(key), Some(agent)) = (key, state.agent.upgrade()) else {
        return;
    };
    let agent = agent.borrow();
    let areas = agent.page_storage.areas().clone();
    let window = agent.frames.storage_window(realm, agent.window);
    let document = areas.enter(&key, window, state.worker_wake.clone());
    state.storage.entered = Some(Entered {
        areas,
        document,
        key,
    });
}

fn entered(host: &SharedHost, realm: RealmId) -> Option<(Areas, DocumentId)> {
    let is_current = {
        let state = host.borrow();
        state.storage.looked_up_for.as_ref() == Some(&state.base_url)
    };
    if !is_current {
        look_up(host, realm);
    }
    let state = host.borrow();
    let entered = state.storage.entered.as_ref()?;
    Some((entered.areas.clone(), entered.document))
}

fn enter_all(host: &SharedHost) {
    let Some(agent) = host.borrow().agent.upgrade() else {
        return;
    };
    let is_new = |host: &SharedHost| {
        host.try_borrow()
            .is_ok_and(|state| state.storage.looked_up_for.is_none())
    };
    let new: Vec<_> = agent
        .borrow()
        .hosts
        .iter()
        .filter(|(_, host)| is_new(host))
        .map(|(&realm, host)| (realm, host.clone()))
        .collect();
    for (realm, host) in new {
        entered(&host, realm);
    }
}

struct Asked {
    host: SharedHost,
    areas: Areas,
    document: DocumentId,
    kind: Kind,
}

impl Asked {
    fn read<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<Option<Self>, E::Error> {
        let session = cx.arg(0);
        let kind = if cx.value_to_number(&session)? == 0.0 {
            Kind::Local
        } else {
            Kind::Session
        };
        let realm = cx.current_realm();
        let Some(host) = current_host(cx) else {
            return Ok(None);
        };
        Ok(entered(&host, realm).map(|(areas, document)| Self {
            host,
            areas,
            document,
            kind,
        }))
    }

    fn address(&self) -> String {
        enter_all(&self.host);
        self.host.borrow().base_url.clone().unwrap_or_default()
    }
}

fn string_or_null<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    text: Option<&[u16]>,
) -> Result<E::Value, E::Error> {
    match text {
        Some(text) => cx.make_dom_string(text),
        None => Ok(cx.make_null()),
    }
}

struct Open;
impl<E: ScriptEngine> NativeFn<E> for Open {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let is_open = Asked::read::<E>(cx)?.is_some();
        Ok(if is_open {
            cx.undefined()
        } else {
            cx.make_null()
        })
    }
}

struct Length;
impl<E: ScriptEngine> NativeFn<E> for Length {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let asked = Asked::read::<E>(cx)?;
        let items = asked.map_or(0, |a| a.areas.len(a.document, a.kind));
        cx.make_string(&items.to_string())
    }
}

struct Key;
impl<E: ScriptEngine> NativeFn<E> for Key {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let index = cx.arg(1);
        let index = cx.value_to_number(&index)? as usize;
        let asked = Asked::read::<E>(cx)?;
        let name = asked.and_then(|a| a.areas.name(a.document, a.kind, index));
        string_or_null::<E>(cx, name.as_deref())
    }
}

struct Get;
impl<E: ScriptEngine> NativeFn<E> for Get {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let name = cx.arg(1);
        let name = cx.value_to_dom_string(&name)?;
        let asked = Asked::read::<E>(cx)?;
        let value = asked.and_then(|a| a.areas.get(a.document, a.kind, &name));
        string_or_null::<E>(cx, value.as_deref())
    }
}

struct Set;
impl<E: ScriptEngine> NativeFn<E> for Set {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let (name, value) = (cx.arg(1), cx.arg(2));
        let name = cx.value_to_dom_string(&name)?;
        let value = cx.value_to_dom_string(&value)?;
        if let Some(asked) = Asked::read::<E>(cx)? {
            let address = asked.address();
            let Asked {
                areas,
                document,
                kind,
                ..
            } = asked;
            if areas.set(document, kind, &name, &value, &address).is_err() {
                return Ok(cx.make_null());
            }
        }
        Ok(cx.undefined())
    }
}

struct Remove;
impl<E: ScriptEngine> NativeFn<E> for Remove {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let name = cx.arg(1);
        let name = cx.value_to_dom_string(&name)?;
        if let Some(asked) = Asked::read::<E>(cx)? {
            let address = asked.address();
            asked
                .areas
                .remove(asked.document, asked.kind, &name, &address);
        }
        Ok(cx.undefined())
    }
}

struct Clear;
impl<E: ScriptEngine> NativeFn<E> for Clear {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some(asked) = Asked::read::<E>(cx)? {
            let address = asked.address();
            asked.areas.clear(asked.document, asked.kind, &address);
        }
        Ok(cx.undefined())
    }
}

struct News;
impl<E: ScriptEngine> NativeFn<E> for News {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let part = cx.arg(0);
        let part = cx.value_to_string(&part)?;
        let Some(host) = current_host(cx) else {
            return Ok(cx.make_null());
        };
        let change = {
            let mut state = host.borrow_mut();
            let news = &mut state.storage.news;
            if part == "address" {
                news.pop_front()
            } else {
                news.front().cloned()
            }
        };
        let Some(change) = change else {
            return Ok(cx.make_null());
        };
        match part.as_str() {
            "next" => cx.make_string(if change.kind == Kind::Local { "0" } else { "1" }),
            "name" => string_or_null::<E>(cx, change.name.as_deref()),
            "old" => string_or_null::<E>(cx, change.old.as_deref()),
            "new" => string_or_null::<E>(cx, change.new.as_deref()),
            _ => cx.make_string(&change.address),
        }
    }
}

pub(crate) fn install<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<Open>("__storageOpen", 1)?;
    engine.set_function::<Length>("__storageLength", 1)?;
    engine.set_function::<Key>("__storageKey", 2)?;
    engine.set_function::<Get>("__storageGet", 2)?;
    engine.set_function::<Set>("__storageSet", 3)?;
    engine.set_function::<Remove>("__storageRemove", 2)?;
    engine.set_function::<Clear>("__storageClear", 1)?;
    engine.set_function::<News>("__storageNews", 1)?;
    engine.eval(include_str!("web_storage.js"))?;
    Ok(())
}

impl<E: ScriptEngine> crate::Runtime<E> {
    pub fn set_page_storage(&mut self, storage: PageStorage, window: WindowId) {
        let hosts: Vec<_> = {
            let mut agent = self.agent.borrow_mut();
            agent.page_storage = storage;
            agent.window = window;
            agent.hosts.values().cloned().collect()
        };
        for host in hosts {
            let mut state = host.borrow_mut();
            state.storage = StorageHost::default();
            state.idb = Default::default();
        }
    }

    pub(crate) fn deliver_storage_news(&mut self) -> usize {
        let mut hosts = self.child_hosts();
        hosts.insert(self.top_realm(), self.host.clone());
        let mut told = 0;
        for (realm, host) in hosts {
            if host.borrow().worker_link.is_some() {
                continue;
            }
            let Some((areas, document)) = entered(&host, realm) else {
                continue;
            };
            if !areas.has_news(document) {
                continue;
            }
            host.borrow_mut().storage.news.extend(areas.news(document));
            while !host.borrow().storage.news.is_empty() && self.host_in_realm(realm).is_ok() {
                let before = host.borrow().storage.news.len();
                if let Err(error) = self.call_task(realm, "__storageNews", &[]) {
                    self.report_script_exception(&format!("storage event: {error}"), None);
                }
                if host.borrow().storage.news.len() == before {
                    host.borrow_mut().storage.news.pop_front();
                }
                told += 1;
                self.perform_microtask_checkpoint();
            }
        }
        told
    }
}
