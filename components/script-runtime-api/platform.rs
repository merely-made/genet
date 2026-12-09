/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Window platform services: `location` (and, as they land, `localStorage` /
//! `history`).
//!
//! Same shape as the other surfaces ([`crate::dom`], [`crate::fetch`]): a few
//! native sinks that reach the host [`HostState`], plus a JS bootstrap that
//! assembles the ergonomic objects. `location` reflects the document URL already
//! held in `HostState::base_url` (the same value `__resolve_url` resolves
//! against), parsed WHATWG-correctly with `url::Url`.

use std::cell::RefCell;
use std::rc::Rc;

use layout_dom_api::{LayoutDom, NodeKind};
use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::{HostState, OwnerResolvedCx};

/// Hide a parsed Scroll-to-Text Fragment directive from every script-visible
/// document URL surface. The ordinary element fragment before `:~:` remains
/// observable and is still available to navigation fallback.
pub(crate) fn script_visible_document_url(input: &str) -> String {
    let Ok(mut url) = url::Url::parse(input) else {
        return input
            .split_once('#')
            .and_then(|(resource, fragment)| {
                fragment
                    .split_once(":~:")
                    .map(|(element, _)| format!("{resource}#{element}"))
            })
            .unwrap_or_else(|| input.to_owned());
    };
    let element_fragment = url.fragment().and_then(|fragment| {
        fragment
            .split_once(":~:")
            .map(|(element, _)| element.to_owned())
    });
    if let Some(element_fragment) = element_fragment {
        url.set_fragment(Some(&element_fragment));
    }
    url.to_string()
}

/// Run `f` against the host state, recovered from the engine host-data slot.
/// `None` when no host state is set.
fn with_host<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&mut HostState) -> R,
) -> Option<R> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let mut host = cell.borrow_mut();
    Some(f(&mut host))
}

// ── location ─────────────────────────────────────────────────────────────────

/// One component of the document URL, mirroring the WHATWG `Location` getters.
/// An absent / unparseable base yields `""` (only `href` survives a base that
/// is not an absolute URL).
fn location_field(href: Option<&str>, field: &str) -> String {
    // No document URL yet -> `about:blank` (the default top-level location).
    let visible_href = script_visible_document_url(href.unwrap_or("about:blank"));
    let href = visible_href.as_str();
    let Ok(u) = url::Url::parse(href) else {
        return if field == "href" {
            href.to_string()
        } else {
            String::new()
        };
    };
    match field {
        "href" => u.as_str().to_string(),
        "protocol" => format!("{}:", u.scheme()),
        "hostname" => u.host_str().unwrap_or_default().to_string(),
        "port" => u.port().map(|p| p.to_string()).unwrap_or_default(),
        "host" => match (u.host_str(), u.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_string(),
            _ => String::new(),
        },
        "pathname" => u.path().to_string(),
        "search" => u.query().map(|q| format!("?{q}")).unwrap_or_default(),
        "hash" => u.fragment().map(|f| format!("#{f}")).unwrap_or_default(),
        "origin" => u.origin().ascii_serialization(),
        _ => String::new(),
    }
}

/// WHATWG-resolve `input` against the document `base` (if absolute); otherwise
/// return `input` unchanged. Shared by `location` and `history`.
fn resolve_against(base: Option<&str>, input: &str) -> String {
    match base.and_then(|b| url::Url::parse(b).ok()) {
        Some(b) => b
            .join(input)
            .map(|u| script_visible_document_url(u.as_str()))
            .unwrap_or_else(|_| script_visible_document_url(input)),
        None => script_visible_document_url(input),
    }
}

/// `__locationField(field)` -> a Location URL component, or the separate
/// retained Document URL for the private `documentURL` selector.
struct LocationField;
impl<E: ScriptEngine> NativeFn<E> for LocationField {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let field = cx.value_to_string(&a0)?;
        let realm = cx.current_realm();
        if field == "fallbackBaseURL" {
            let base = with_host::<E, _>(cx, |h| h.fallback_base_url().unwrap_or("about:blank").to_owned())
                .unwrap_or_else(|| "about:blank".into());
            return cx.make_string(&base);
        }
        let document_url = field == "documentURL";
        let href = with_host::<E, _>(cx, |h| {
            let detached = !document_url
                && h.agent
                    .upgrade()
                    .is_some_and(|agent| agent.borrow().frames.document_is_detached(realm));
            if detached { None } else { h.base_url.clone() }
        })
        .flatten();
        let out = location_field(href.as_deref(), if document_url { "href" } else { &field });
        cx.make_string(&out)
    }
}

struct DocumentLastModified;
impl<E: ScriptEngine> NativeFn<E> for DocumentLastModified {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let timestamp = with_host::<E, _>(cx, |host| {
            host.document_response_headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("last-modified"))
                .and_then(|(_, value)| crate::fetch::parse_http_date_millis(value))
        })
        .flatten();
        match timestamp {
            Some(timestamp) => cx.make_string(&timestamp.to_string()),
            None => Ok(cx.make_null()),
        }
    }
}

/// Read through the reflector's current owner, retaining the native host as a
/// fallback only after its execution registration has been retired.
struct NodeBaseURI;
impl<E: ScriptEngine> NativeFn<E> for NodeBaseURI {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let selector = cx.arg(1);
        let selector = cx.value_to_string(&selector)?;
        let fallback_arg = cx.arg(2);
        let document_fallback = cx.value_to_string(&fallback_arg)?;
        let value = cx.arg(0);
        let raw = cx
            .reflector_data(&value)
            .ok_or_else(|| cx.error("Illegal Node receiver"))?;
        let start = crate::dom::adoption::current_host(cx)
            .ok_or_else(|| cx.error("DOM host is unavailable"))?;
        let id = crate::NodeId::from_raw(raw);
        let owner_registered = crate::dom::adoption::owner_host(&start, id).is_some();
        let host = if owner_registered {
            crate::dom::adoption::resolve_owner(cx, raw)?.host().clone()
        } else if start.borrow().dom.is_live(id) {
            start
        } else {
            return Err(cx.error("DOM node is no longer live"));
        };
        let host = host.borrow();
        if selector == "nonPrimaryTree" {
            let non_primary = owner_registered && host.dom.tree_root(id) != Some(host.dom.document());
            return cx.make_string(if non_primary { "true" } else { "false" });
        }
        let secondary_document = id != host.dom.document() && host.dom.kind(id) == NodeKind::Document;
        if secondary_document && !document_fallback.is_empty() {
            let out = match selector.as_str() {
                "fallback" | "document" => document_fallback,
                _ => host.secondary_document_base_url(id, &document_fallback),
            };
            return cx.make_string(&out);
        }
        let base = if selector == "document" {
            let url = if secondary_document { None } else { host.base_url.as_deref() };
            Some(script_visible_document_url(url.unwrap_or("about:blank")))
        } else if selector == "fallback" {
            host.fallback_base_url().map(str::to_owned)
        } else {
            host.document_base_url()
        }
        .unwrap_or_else(|| "about:blank".into());
        cx.make_string(&base)
    }
}

/// Parse a URL using its owner document's encoding for URL queries. Return
/// components for hyperlinks, or the serialized URL with the raw input fallback
/// for form actions.
struct ParseDocumentUrl;
impl<E: ScriptEngine> NativeFn<E> for ParseDocumentUrl {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let doc = cx.arg(0);
        let node = cx.owned_node(&doc)?.ok_or_else(|| cx.error("Document receiver required"))?;
        let encoding = node.with_dom(|dom| dom.document_encoding(node.id()))
            .ok_or_else(|| cx.error("Document receiver required"))?.encoding;
        let encoding = encoding.output_encoding();
        let input_arg = cx.arg(1);
        let input = cx.value_to_string(&input_arg)?;
        let base_arg = cx.arg(2);
        let base = cx.value_to_string(&base_arg)?;
        let encode: &dyn for<'a> Fn(&'a str) -> std::borrow::Cow<'a, [u8]> = &|s| {
            let (bytes, _, had_errors) = encoding.encode(s);
            if !had_errors { return bytes; }
            // The query parser has already split on '#', so numeric references
            // here are encoding_rs's replacements for unmappable code points.
            let mut out = Vec::with_capacity(bytes.len());
            let mut i = 0;
            while i < bytes.len() {
                if bytes.get(i..i + 2) == Some(b"&#") {
                    let mut end = i + 2;
                    while end < bytes.len() && bytes[end].is_ascii_digit() { end += 1; }
                    if end > i + 2 && bytes.get(end) == Some(&b';') {
                        out.extend_from_slice(b"%26%23");
                        out.extend_from_slice(&bytes[i + 2..end]);
                        out.extend_from_slice(b"%3B");
                        i = end + 1;
                        continue;
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            std::borrow::Cow::Owned(out)
        };
        let base = url::Url::parse(&base).ok();
        let format = cx.arg(3);
        let format = cx.value_to_string(&format)?;
        let parsed = url::Url::options()
            .base_url(base.as_ref())
            .encoding_override(Some(encode))
            .parse(&input);
        let result = if format == "components" {
            parsed.map(|url| crate::fetch::url_components_json(&url)).unwrap_or_default()
        } else {
            parsed.map(|url| url.to_string()).unwrap_or(input)
        };
        cx.make_string(&result)
    }
}

/// Update a parsed hyperlink URL, returning an empty string for setters whose
/// preconditions prohibit writing back to the href content attribute.
struct SetHyperlinkUrlComponent;
impl<E: ScriptEngine> NativeFn<E> for SetHyperlinkUrlComponent {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        use url::quirks;

        let href = cx.arg(0);
        let href = cx.value_to_string(&href)?;
        let name = cx.arg(1);
        let name = cx.value_to_string(&name)?;
        let value = cx.arg(2);
        let value = cx.value_to_string(&value)?;
        let Ok(mut url) = url::Url::parse(&href) else {
            return cx.make_string("");
        };
        match name.as_str() {
            "host" | "hostname" | "pathname" if url.cannot_be_a_base() => {
                return cx.make_string("");
            },
            "username" | "password" | "port"
                if quirks::hostname(&url).is_empty() || url.scheme() == "file" =>
            {
                return cx.make_string("");
            },
            _ => {},
        }
        match name.as_str() {
            "protocol" => { let _ = quirks::set_protocol(&mut url, &value); },
            "username" => { let _ = quirks::set_username(&mut url, &value); },
            "password" => { let _ = quirks::set_password(&mut url, &value); },
            "host" => { let _ = quirks::set_host(&mut url, &value); },
            "hostname" => { let _ = quirks::set_hostname(&mut url, &value); },
            "port" => { let _ = quirks::set_port(&mut url, &value); },
            "pathname" => quirks::set_pathname(&mut url, &value),
            "search" => quirks::set_search(&mut url, &value),
            "hash" => quirks::set_hash(&mut url, &value),
            _ => return cx.make_string(""),
        }
        cx.make_string(url.as_str())
    }
}

struct EnvironmentOrigin;
impl<E: ScriptEngine> NativeFn<E> for EnvironmentOrigin {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let realm = cx.current_realm();
        let arg = cx.arg(0);
        let selector = cx.value_to_string(&arg)?;
        if selector == "realm" {
            return cx.make_string(&realm.to_string());
        }
        let target = selector.parse().unwrap_or(realm);
        let agent = with_host::<E, _>(cx, |h| h.agent.upgrade()).flatten();
        let origin = agent
            .map(|agent| {
                let a = agent.borrow();
                if realm != target && !a.frames.same_origin(realm, target) {
                    return "__security_error__".to_owned();
                }
                // Context origins include inherited and sandboxed origins. A bare
                // runtime or worker has no context tree, so use its host URL.
                a.frames.environment_origin(target).unwrap_or_else(|| {
                    a.hosts
                        .get(&target)
                        .map(|host| location_field(host.borrow().base_url.as_deref(), "origin"))
                        .unwrap_or_else(|| "null".into())
                })
            })
            .unwrap_or_else(|| "null".into());
        cx.make_string(&origin)
    }
}

struct AncestorOrigins;
impl<E: ScriptEngine> NativeFn<E> for AncestorOrigins {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let realm = cx.current_realm();
        let arg = cx.arg(0);
        let selector = cx.value_to_string(&arg)?;
        if selector == "realm" {
            return cx.make_string(&realm.to_string());
        }
        let target = selector.parse().unwrap_or(realm);
        let (origins, allowed) = with_host::<E, _>(cx, |h| {
            h.agent
                .upgrade()
                .map(|agent| {
                    let a = agent.borrow();
                    let origins = a.frames.ancestor_origins(target);
                    let allowed =
                        origins.is_none() || realm == target || a.frames.same_origin(realm, target);
                    (origins, allowed)
                })
                .unwrap_or_else(|| (Some(Vec::new()), true))
        })
        .unwrap_or((None, true));
        if !allowed {
            return cx.make_string("__security_error__");
        }
        let json = origins
            .map(|values| {
                format!(
                    "[{}]",
                    values
                        .iter()
                        .map(|s| crate::js_str(s))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            })
            .unwrap_or_else(|| "null".into());
        cx.make_string(&json)
    }
}

// ── localStorage ─────────────────────────────────────────────────────────────

/// The host's backing for `localStorage` (e.g. a durable, persona + origin-partitioned
/// store over eidetic). When set, the `localStorage` sinks route through it instead of
/// the in-memory [`HostState::storage`] default (kept for tests / WPT / no-host runs).
/// Methods mirror the WHATWG `Storage` interface; the host owns persistence and the
/// insertion order that `key(n)` / `length` report. Install with
/// [`Runtime::set_local_storage_provider`](crate::Runtime::set_local_storage_provider).
pub trait StorageProvider {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    fn remove(&self, key: &str);
    fn clear(&self);
    /// The nth key in insertion order, or `None` when out of range.
    fn key(&self, index: usize) -> Option<String>;
    fn length(&self) -> usize;
}

/// Clone the localStorage provider out of host state (so it is not borrowed while
/// invoked). `None` = no provider, so the sinks fall back to in-memory storage.
fn host_local_storage<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Option<Rc<dyn StorageProvider>> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let provider = cell.borrow().local_storage.clone();
    provider
}

/// `__storageGet(key)` -> the stored value, or `null` if absent.
struct StorageGet;
impl<E: ScriptEngine> NativeFn<E> for StorageGet {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let key = cx.value_to_string(&a0)?;
        let value = match host_local_storage::<E>(cx) {
            Some(provider) => provider.get(&key),
            None => with_host::<E, _>(cx, |h| {
                h.storage
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.clone())
            })
            .flatten(),
        };
        match value {
            Some(v) => cx.make_string(&v),
            None => Ok(cx.make_null()),
        }
    }
}

/// `__storageSet(key, value)` -> insert or replace, preserving insertion order.
struct StorageSet;
impl<E: ScriptEngine> NativeFn<E> for StorageSet {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let key = cx.value_to_string(&a0)?;
        let a1 = cx.arg(1);
        let value = cx.value_to_string(&a1)?;
        if let Some(provider) = host_local_storage::<E>(cx) {
            provider.set(&key, &value);
        } else {
            with_host::<E, _>(cx, |h| {
                if let Some(entry) = h.storage.iter_mut().find(|(k, _)| *k == key) {
                    entry.1 = value;
                } else {
                    h.storage.push((key, value));
                }
            });
        }
        Ok(cx.undefined())
    }
}

/// `__storageRemove(key)` -> remove if present.
struct StorageRemove;
impl<E: ScriptEngine> NativeFn<E> for StorageRemove {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let key = cx.value_to_string(&a0)?;
        if let Some(provider) = host_local_storage::<E>(cx) {
            provider.remove(&key);
        } else {
            with_host::<E, _>(cx, |h| h.storage.retain(|(k, _)| *k != key));
        }
        Ok(cx.undefined())
    }
}

/// `__storageClear()` -> empty the store.
struct StorageClear;
impl<E: ScriptEngine> NativeFn<E> for StorageClear {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        if let Some(provider) = host_local_storage::<E>(cx) {
            provider.clear();
        } else {
            with_host::<E, _>(cx, |h| h.storage.clear());
        }
        Ok(cx.undefined())
    }
}

/// `__storageKey(index)` -> the nth key in insertion order, or `null`.
struct StorageKey;
impl<E: ScriptEngine> NativeFn<E> for StorageKey {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let index = cx.value_to_string(&a0)?.parse::<usize>().ok();
        let key = match host_local_storage::<E>(cx) {
            Some(provider) => index.and_then(|i| provider.key(i)),
            None => with_host::<E, _>(cx, |h| {
                index.and_then(|i| h.storage.get(i)).map(|(k, _)| k.clone())
            })
            .flatten(),
        };
        match key {
            Some(k) => cx.make_string(&k),
            None => Ok(cx.make_null()),
        }
    }
}

/// `__storageLength()` -> the key count, as a string (no number-minting primitive
/// yet, so JS does `Number(...)`).
struct StorageLength;
impl<E: ScriptEngine> NativeFn<E> for StorageLength {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let n = match host_local_storage::<E>(cx) {
            Some(provider) => provider.length(),
            None => with_host::<E, _>(cx, |h| h.storage.len()).unwrap_or(0),
        };
        cx.make_string(&n.to_string())
    }
}

// ── history ──────────────────────────────────────────────────────────────────

/// A realm with a browsing context uses its session history. Bare Window
/// realms use the same `SessionHistory` type through `with_bare_history`.
fn context_history<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&mut browsing_context_api::BrowsingContext) -> R,
) -> Option<R> {
    let realm = cx.current_realm();
    crate::frames::with_context::<E, R>(cx, realm, f)
}

/// Adopt `url` as the document URL of the realm `cx` is in.
fn adopt_document_url<E: ScriptEngine>(cx: &mut E::CallCx<'_>, url: &str) {
    with_host::<E, _>(cx, |h| {
        let _ = h.document_base_url();
        h.base_url = Some(url.to_owned());
    });
}

/// `__historyPush(stateRecord, url, hasUrl)` -> push a new entry (dropping any
/// forward entries) and make it current. `hasUrl == "true"` resolves `url`
/// against the current document URL and adopts it; otherwise the URL is unchanged.
struct HistoryPush;
impl<E: ScriptEngine> NativeFn<E> for HistoryPush {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        history_write::<E>(cx, false)
    }
}

/// `__historyReplace(stateRecord, url, hasUrl)` -> replace the current entry in
/// place (same `hasUrl` semantics as push).
struct HistoryReplace;
impl<E: ScriptEngine> NativeFn<E> for HistoryReplace {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        history_write::<E>(cx, true)
    }
}

/// The shared body of `pushState` and `replaceState`. Neither navigates: the
/// document stays, and only the session history and the document URL move.
fn history_write<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    replace: bool,
) -> Result<E::Value, E::Error> {
    let a0 = cx.arg(0);
    let state = cx.value_to_string(&a0)?;
    let a1 = cx.arg(1);
    let url = cx.value_to_string(&a1)?;
    let a2 = cx.arg(2);
    let has_url = cx.value_to_string(&a2)? == "true";
    let base = with_host::<E, _>(cx, |h| h.base_url.clone()).flatten();
    let entry_url = if has_url {
        let resolution_base = with_host::<E, _>(cx, |h| h.document_base_url()).flatten();
        resolve_against(resolution_base.as_deref(), &url)
    } else {
        base.clone().unwrap_or_else(|| "about:blank".to_string())
    };
    let joined = context_history::<E, _>(cx, |context| {
        // Stamped with the document showing now: a `pushState` entry is an
        // entry *of this document*, and traversing back to it must not reload.
        let entry = browsing_context_api::HistoryEntry {
            url: entry_url.clone(),
            state: Some(state.clone()),
            title: None,
            document: context.document_serial(),
        };
        if replace {
            context.history_mut().replace(entry);
        } else {
            context.history_mut().push(entry);
        }
        context.set_document_url(entry_url.clone());
    })
    .is_some();
    if joined {
        if has_url {
            adopt_document_url::<E>(cx, &entry_url);
        }
        return Ok(cx.undefined());
    }
    crate::frames::with_bare_history::<E, _>(cx, |history| {
        let mut entry = browsing_context_api::HistoryEntry::for_url(entry_url.clone());
        entry.state = Some(state);
        if replace { history.replace(entry); } else { history.push(entry); }
    });
    if has_url { adopt_document_url::<E>(cx, &entry_url); }
    Ok(cx.undefined())
}

/// `__historyState()` -> the current entry's structured-clone record text.
/// An empty string represents a navigation entry with null state.
struct HistoryState;
impl<E: ScriptEngine> NativeFn<E> for HistoryState {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let state = context_history::<E, _>(cx, |context| context.history().current().state.clone())
        .or_else(|| {
            crate::frames::with_bare_history::<E, _>(cx, |history| history.current().state.clone())
        })
        .flatten()
        .unwrap_or_default();
        cx.make_string(&state)
    }
}

/// `__historyLength()` -> the entry count, as a string.
struct HistoryLength;
impl<E: ScriptEngine> NativeFn<E> for HistoryLength {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let n = context_history::<E, _>(cx, |context| context.history().len())
            .or_else(|| crate::frames::with_bare_history::<E, _>(cx, |history| history.len()))
            .unwrap_or(1);
        cx.make_string(&n.to_string())
    }
}

/// `__historyGo(delta)` -> traverse the session history by `delta`.
///
/// A traversal to an entry for the *same* document keeps it: the URL moves, and
/// `popstate` is fired from a task, plus `hashchange` when only the fragment
/// changed. A traversal to a different document is a navigation like any other,
/// and replaces the realm. An out-of-range traversal is a no-op, which is what
/// HTML specifies rather than a clamp.
struct HistoryGo;
impl<E: ScriptEngine> NativeFn<E> for HistoryGo {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let a0 = cx.arg(0);
        let delta = cx.value_to_string(&a0)?.parse::<i64>().unwrap_or(0);
        let current = with_host::<E, _>(cx, |h| h.base_url.clone())
            .flatten()
            .unwrap_or_else(|| "about:blank".to_string());
        let moved = context_history::<E, _>(cx, |context| {
            let (target_index, entry) = context.history().target(delta)?;
            let entry = entry.clone();
            let showing = context.document_serial();
            let same_document = entry.document == showing;
            if same_document {
                context.history_mut().go(delta)?;
                context.set_document_url(entry.url.clone());
                Some((entry, true, None))
            } else {
                let traversal = crate::frames::HistoryTraversal::new(context.history(), target_index);
                Some((entry, false, Some(traversal)))
            }
        });
        let Some(moved) = moved else {
            // Bare Window profile: traversal updates its URL without events.
            let url = crate::frames::with_bare_history::<E, _>(cx, |history| {
                history.go(delta).map(|entry| entry.url.clone())
            }).flatten();
            if let Some(url) = url { adopt_document_url::<E>(cx, &url); }
            return Ok(cx.undefined());
        };
        let Some((entry, same_document, traversal)) = moved else {
            return Ok(cx.undefined());
        };
        if !same_document {
            let realm = cx.current_realm();
            // Select only after policy and response acceptance, when the queued
            // target still belongs to this exact history generation.
            return crate::frames::navigate_history_entry::<E>(
                cx, realm, &entry.url, traversal.expect("cross-document target"),
            );
        }
        adopt_document_url::<E>(cx, &entry.url);
        let state = entry.state.unwrap_or_default();
        let hashed = entry.url != current;
        let script = format!(
            "__historyQueueTraversalEvents({state}, {hashed}, {old}, {new})",
            state = crate::js_str(&state),
            hashed = hashed,
            old = crate::js_str(&current),
            new = crate::js_str(&entry.url),
        );
        E::eval_from_call(cx, &script).map_err(|error| cx.error(&error.to_string()))?;
        Ok(cx.undefined())
    }
}

pub(crate) fn install_platform_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<LocationField>("__locationField", 1)?;
    engine.set_function::<DocumentLastModified>("__documentLastModified", 0)?;
    engine.set_function::<NodeBaseURI>("__nodeBaseURI", 3)?;
    engine.set_function::<ParseDocumentUrl>("__parseDocumentUrl", 4)?;
    engine.set_function::<SetHyperlinkUrlComponent>("__setHyperlinkUrlComponent", 3)?;
    engine.set_function::<AncestorOrigins>("__ancestorOrigins", 1)?;
    engine.set_function::<EnvironmentOrigin>("__environmentOrigin", 1)?;
    engine.set_function::<HistoryPush>("__historyPush", 3)?;
    engine.set_function::<HistoryReplace>("__historyReplace", 3)?;
    engine.set_function::<HistoryState>("__historyState", 0)?;
    engine.set_function::<HistoryLength>("__historyLength", 0)?;
    engine.set_function::<HistoryGo>("__historyGo", 1)?;
    engine.set_function::<StorageGet>("__storageGet", 1)?;
    engine.set_function::<StorageSet>("__storageSet", 2)?;
    engine.set_function::<StorageRemove>("__storageRemove", 1)?;
    engine.set_function::<StorageClear>("__storageClear", 0)?;
    engine.set_function::<StorageKey>("__storageKey", 1)?;
    engine.set_function::<StorageLength>("__storageLength", 0)?;
    engine.eval(PLATFORM_BOOTSTRAP)?;
    Ok(())
}

/// ES5-flavored (no classes / `let`) for the widest backend coverage, matching
/// the other bootstraps.
const PLATFORM_BOOTSTRAP: &str = r#"
(function() {
  // ── location ── a LIVE view of the document URL (HostState.base_url): the
  // getters re-read it each access, so it stays correct after `assign` / `href =`
  // (unlike a snapshot). `set_base_url` only updates the host's base URL now.
  var location = {};
  // DOMStringList has indexed getters, not Array mutation methods. Its backing
  // strings are private snapshots; retaining one never retains a Document.
  var platformState = globalThis.__agentTimers;
  var globalOrigins = platformState.globalOrigins || (platformState.globalOrigins = new WeakMap());
  globalOrigins.set(globalThis, __environmentOrigin('realm'));
  if (typeof __windowProxyGlobal !== 'undefined') {
    globalOrigins.set(__windowProxyGlobal, __environmentOrigin('realm'));
  }
  Object.defineProperty(globalThis, 'origin', {
    configurable: true, enumerable: true,
    get: function() {
      var realm = globalOrigins.get(this);
      if (realm === undefined) throw new TypeError('Illegal invocation');
      var origin = __environmentOrigin(realm);
      if (origin === '__security_error__') throw new DOMException('Cross-origin Window access', 'SecurityError');
      return origin;
    },
    set: function(value) {
      if (!globalOrigins.has(this)) throw new TypeError('Illegal invocation');
      Object.defineProperty(this, 'origin', {configurable:true, enumerable:true, writable:true, value:value});
    }
  });
  // Secure Contexts: whether the global's origin is potentially trustworthy
  // (https/wss, or a loopback host over http/ws). An opaque origin is not. The
  // ancestor condition for nested contexts is not applied here.
  function trustworthyOrigin(origin) {
    var m = /^([a-z][a-z0-9+.-]*):\/\/([^\/:]*|\[[^\]]*\])(?::\d+)?$/.exec(origin);
    if (!m) return false;
    if (m[1] === 'https' || m[1] === 'wss') return true;
    if (m[1] !== 'http' && m[1] !== 'ws') return false;
    var host = m[2];
    return host === 'localhost' || /\.localhost$/.test(host) || host === '[::1]' || /^127\.\d+\.\d+\.\d+$/.test(host);
  }
  Object.defineProperty(globalThis, 'isSecureContext', {
    configurable: true, enumerable: true,
    get: function() {
      var realm = globalOrigins.get(this);
      if (realm === undefined) throw new TypeError('Illegal invocation');
      var origin = __environmentOrigin(realm);
      if (origin === '__security_error__') throw new DOMException('Cross-origin Window access', 'SecurityError');
      return trustworthyOrigin(origin);
    }
  });
  var stringLists = platformState.domStringLists || (platformState.domStringLists = new WeakMap());
  var locations = platformState.locations || (platformState.locations = new WeakMap());
  function DOMStringList() { throw new TypeError('Illegal constructor'); }
  function strings(receiver) {
    var data = stringLists.get(receiver);
    if (!data) throw new TypeError('Illegal invocation');
    return data;
  }
  Object.defineProperty(DOMStringList.prototype, 'length', {
    configurable: true, enumerable: true,
    get: function() { return strings(this).length; }
  });
  Object.defineProperty(DOMStringList.prototype, 'item', {
    configurable: true, enumerable: true, writable: true,
    value: function(index) {
      var data = strings(this);
      if (!arguments.length) throw new TypeError('Missing index');
      index = (+index) >>> 0;
      return index < data.length ? data[index] : null;
    }
  });
  Object.defineProperty(DOMStringList.prototype, 'contains', {
    configurable: true, enumerable: true, writable: true,
    value: function(value) {
      var data = strings(this);
      if (!arguments.length || typeof value === 'symbol') throw new TypeError('Expected a string');
      return data.indexOf(String(value)) !== -1;
    }
  });
  Object.defineProperty(DOMStringList.prototype, Symbol.toStringTag, {configurable:true, value:'DOMStringList'});
  Object.defineProperty(DOMStringList.prototype, Symbol.iterator, {configurable:true, writable:true, value:Array.prototype[Symbol.iterator]});
  function makeStringList(data) {
    var target = Object.create(DOMStringList.prototype);
    for (var index = 0; index < data.length; index++) {
      Object.defineProperty(target, String(index), {configurable:true, enumerable:true, value:data[index]});
    }
    function indexKey(key) { return typeof key === 'string' && key !== '4294967295' && String(key >>> 0) === key; }
    var list = new Proxy(target, {
      defineProperty: function(t,k,d) { return !indexKey(k) && Reflect.defineProperty(t,k,d); },
      deleteProperty: function(t,k) { return !(indexKey(k) && (k >>> 0) < data.length) && Reflect.deleteProperty(t,k); },
      preventExtensions: function() { return false; }
    });
    stringLists.set(list, data);
    return list;
  }
  // Exposed to windows and workers; IndexedDB makes its lists here too.
  globalThis.DOMStringList = DOMStringList;
  platformState.makeStringList = makeStringList;
  if (typeof window !== 'undefined') {
    var locationRealm = __ancestorOrigins('realm');
    locations.set(location, {realm:locationRealm, document:makeStringList(JSON.parse(__ancestorOrigins(locationRealm)) || []), empty:makeStringList([])});
    Object.defineProperty(location, 'ancestorOrigins', {
      enumerable: true,
      get: function() {
        var state = locations.get(this);
        if (!state) throw new TypeError('Illegal invocation');
        var snapshot = __ancestorOrigins(state.realm);
        if (snapshot === '__security_error__') throw new DOMException('Cross-origin Location access', 'SecurityError');
        if (snapshot === 'null') {
          state.document = null;
          return state.empty;
        }
        return state.document;
      }
    });
  }
  var getOnly = ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin'];
  for (var i = 0; i < getOnly.length; i++) {
    (function(p) {
      Object.defineProperty(location, p, {
        enumerable: true,
        configurable: true,
        get: function() { return __locationField(p); },
      });
    })(getOnly[i]);
  }
  // Assignment, `assign`, `replace` and `reload` all go through HTML's
  // "navigate": a fragment-only change keeps the document and fires
  // `hashchange`, and anything else replaces the document, the realm and the
  // session-history entry. The browsing context, its container element and its
  // WindowProxy are the same objects on the other side.
  Object.defineProperty(location, 'href', {
    enumerable: true,
    configurable: true,
    get: function() { return __locationField('href'); },
    set: function(v) { __navigate(String(v), 'assign'); },
  });
  location.assign = function(url) { __navigate(String(url), 'assign'); };
  location.replace = function(url) { __navigate(String(url), 'replace'); };
  // A reload is a replace-flavoured navigation to the document's own URL.
  location.reload = function() { __navigate(__locationField('href'), 'reload'); };
  location.toString = function() { return __locationField('href'); };
  globalThis.location = location;
  if (globalThis.window === globalThis) {
    var readEnvironmentOrigin = __environmentOrigin, originRealm = readEnvironmentOrigin('realm');
    var readLocation = __locationField, readLastModified = __documentLastModified;
    var parsePlatformURL = __url_parse, parsePlatformJSON = JSON.parse;
    globalThis.__domBindDocumentPlatform({
      location: location,
      readURL: function() { return readLocation('documentURL'); },
      readOrigin: function() { return readEnvironmentOrigin(originRealm); },
      readLastModified: function() { return readLastModified(); }
    }, function(origin) {
      var components = parsePlatformURL(origin, '');
      return components ? parsePlatformJSON(components).hostname : '';
    });
    delete globalThis.__domBindDocumentPlatform;
  }
  delete globalThis.__documentLastModified;

  // ── localStorage ── an in-memory Storage (one origin per runtime). The methods
  // sit on a backing object; a Proxy adds the named-property access Storage has
  // (`localStorage.foo`, `'foo' in localStorage`, `delete`, `Object.keys`).
  var storageApi = {
    getItem: function(k) { return __storageGet(String(k)); },
    setItem: function(k, v) { __storageSet(String(k), String(v)); },
    removeItem: function(k) { __storageRemove(String(k)); },
    clear: function() { __storageClear(); },
    key: function(i) { return __storageKey(String(i >>> 0)); },
  };
  Object.defineProperty(storageApi, 'length', {
    configurable: true,
    get: function() { return Number(__storageLength()); },
  });
  var reserved = { getItem: 1, setItem: 1, removeItem: 1, clear: 1, key: 1, length: 1 };
  globalThis.localStorage = new Proxy(storageApi, {
    get: function(target, prop) {
      if (typeof prop !== 'string' || reserved[prop]) { return target[prop]; }
      var v = __storageGet(prop);
      return v === null ? undefined : v;
    },
    set: function(target, prop, value) {
      if (typeof prop === 'string' && !reserved[prop]) { __storageSet(prop, String(value)); }
      return true;
    },
    has: function(target, prop) {
      if (typeof prop === 'string' && reserved[prop]) { return true; }
      return typeof prop === 'string' && __storageGet(prop) !== null;
    },
    deleteProperty: function(target, prop) {
      if (typeof prop === 'string' && !reserved[prop]) { __storageRemove(prop); }
      return true;
    },
    ownKeys: function() {
      var keys = [];
      var n = Number(__storageLength());
      for (var i = 0; i < n; i++) { keys.push(__storageKey(String(i))); }
      return keys;
    },
    getOwnPropertyDescriptor: function(target, prop) {
      if (typeof prop === 'string' && reserved[prop]) {
        return Object.getOwnPropertyDescriptor(target, prop);
      }
      var v = __storageGet(String(prop));
      if (v === null) { return undefined; }
      return { value: v, writable: true, enumerable: true, configurable: true };
    },
  });

  // ── history ── Each entry stores a detached structured-clone record.
  // Capture the codec here so authored replacements of its global names cannot
  // change history writes, reads or traversal events.
  var serializeHistoryState = globalThis.__scSerialize;
  var deserializeHistoryState = globalThis.__scDeserialize;
  var pushHistory = __historyPush, replaceHistory = __historyReplace;
  var readHistory = __historyState, lengthHistory = __historyLength, goHistory = __historyGo;
  var HistoryString = String, HistoryNumber = Number;
  var HistoryEvent = Event, defineHistoryProperty = Object.defineProperty;
  var queueHistoryTask = setTimeout, dispatchHistoryEvent = globalThis.dispatchEvent;
  var historyEventTask = globalThis.__agentTimers.eventTask;
  function readHistoryState(record) {
    return record === '' ? null : deserializeHistoryState(record);
  }
  defineHistoryProperty(globalThis, '__historyQueueTraversalEvents', {
    value: function(record, hashed, oldURL, newURL) {
      queueHistoryTask(function() { historyEventTask(function() {
        var event = new HistoryEvent('popstate');
        defineHistoryProperty(event, 'state', {
          value: readHistoryState(record), enumerable: true, configurable: true
        });
        dispatchHistoryEvent.call(globalThis, event);
        if (hashed) {
          var hashEvent = new HistoryEvent('hashchange');
          defineHistoryProperty(hashEvent, 'oldURL', {
            value: oldURL, enumerable: true, configurable: true
          });
          defineHistoryProperty(hashEvent, 'newURL', {
            value: newURL, enumerable: true, configurable: true
          });
          dispatchHistoryEvent.call(globalThis, hashEvent);
        }
      }); }, 0);
    }
  });
  var history = {
    pushState: function(state, title, url) {
      pushHistory(serializeHistoryState(state), url == null ? '' : HistoryString(url), url == null ? 'false' : 'true');
    },
    replaceState: function(state, title, url) {
      replaceHistory(serializeHistoryState(state), url == null ? '' : HistoryString(url), url == null ? 'false' : 'true');
    },
    go: function(delta) { goHistory(HistoryString((delta || 0) | 0)); },
    back: function() { goHistory('-1'); },
    forward: function() { goHistory('1'); },
  };
  Object.defineProperty(history, 'state', {
    enumerable: true, configurable: true,
    get: function() { return readHistoryState(readHistory()); },
  });
  Object.defineProperty(history, 'length', {
    enumerable: true, configurable: true,
    get: function() { return HistoryNumber(lengthHistory()); },
  });
  globalThis.history = history;
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FetchHandler, FetchOutcome, FetchRequest, Runtime};
    use std::{cell::RefCell, rc::Rc};

    #[derive(Clone, Default)]
    struct DocumentFetch(Rc<RefCell<Vec<(String, String)>>>);

    impl FetchHandler for DocumentFetch {
        fn fetch(&self, request: FetchRequest) -> FetchOutcome {
            self.0
                .borrow_mut()
                .push((request.method, request.url.clone()));
            let body = match request.url.as_str() {
                "https://example.com/c.html" => b"<p id=marker>document c</p>".to_vec(),
                "https://example.com/d.html" => b"<p id=marker>document d</p>".to_vec(),
                _ => return FetchOutcome::network_error(),
            };
            FetchOutcome {
                network_error: false,
                status: 200,
                status_text: "OK".into(),
                response_type: "basic".into(),
                url: request.url,
                redirected: false,
                headers: vec![("content-type".into(), "text/html".into())],
                body,
            }
        }
    }

    /// `location` reflects the document URL (`HostState::base_url`), parsed into
    /// the WHATWG components.
    fn location_reflects_base_url<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com:8080/dir/page.html?q=1#frag")
            .expect("base url");
        rt.eval(
            "console.log(location.href);\
             console.log(location.protocol);\
             console.log(location.host);\
             console.log(location.hostname);\
             console.log(location.port);\
             console.log(location.pathname);\
             console.log(location.search);\
             console.log(location.hash);\
             console.log(location.origin);\
             console.log('' + location);",
        )
        .expect("location script");
        assert_eq!(
            rt.host().borrow().console,
            vec![
                "https://example.com:8080/dir/page.html?q=1#frag",
                "https:",
                "example.com:8080",
                "example.com",
                "8080",
                "/dir/page.html",
                "?q=1",
                "#frag",
                "https://example.com:8080",
                "https://example.com:8080/dir/page.html?q=1#frag",
            ],
        );
    }

    /// `location.assign` / `location.href =` resolve relative to the current URL
    /// and update what the getters (and `__resolve_url`) read - **once the
    /// navigation they queue has run**.
    ///
    /// HTML's "navigate" is a task, not a synchronous call, so a read taken in
    /// the same script still sees the URL the document was loaded with. That is
    /// what a browser does, and since the top-level context now navigates by
    /// the same route a child does - unload, new realm, new `Document` - it is
    /// what genet does too. The synchronous URL move this test used to assert
    /// was an artifact of a top-level navigation that only ever edited the base
    /// URL of a realm it could not replace.
    fn location_assign_updates_url<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/a/b.html")
            .expect("base url");
        let fetch = DocumentFetch::default();
        rt.set_fetch_handler(Box::new(fetch.clone()));
        let initial_realm = rt.top_realm();
        rt.eval("location.assign('../c.html'); console.log(location.href);")
            .expect("assign script");
        assert_eq!(
            rt.host().borrow().console,
            vec!["https://example.com/a/b.html"],
            "the navigation is queued; this read precedes it"
        );
        rt.run_event_loop(16).expect("drain the navigation");
        let c_realm = rt.top_realm();
        assert_ne!(
            c_realm, initial_realm,
            "the first response opened a new realm"
        );
        rt.eval("console.log(location.href); location.href = 'd.html';")
            .expect("read and reassign");
        assert_eq!(
            rt.host().borrow().console,
            vec!["https://example.com/c.html"],
            "the first navigation ran, and its document's console is its own"
        );
        let c_document = rt.eval("document.URL").expect("document URL");
        assert_eq!(
            rt.value_to_string(&c_document).unwrap(),
            "https://example.com/c.html"
        );
        let c_content = rt
            .eval("document.getElementById('marker').textContent")
            .expect("loaded document c");
        assert_eq!(rt.value_to_string(&c_content).unwrap(), "document c");
        let c_history = rt.eval("String(history.length)").expect("history length");
        assert_eq!(rt.value_to_string(&c_history).unwrap(), "2");
        rt.run_event_loop(16).expect("drain the second navigation");
        assert_ne!(
            rt.top_realm(),
            c_realm,
            "the second response opened a new realm"
        );
        rt.eval("console.log(location.href); console.log(location.pathname);")
            .expect("read back");
        assert_eq!(
            rt.host().borrow().console,
            vec!["https://example.com/d.html", "/d.html"],
            "the second navigation moved the URL and replaced the document again"
        );
        let d_document = rt.eval("document.URL").expect("document URL");
        assert_eq!(
            rt.value_to_string(&d_document).unwrap(),
            "https://example.com/d.html"
        );
        let d_content = rt
            .eval("document.getElementById('marker').textContent")
            .expect("loaded document d");
        assert_eq!(rt.value_to_string(&d_content).unwrap(), "document d");
        let d_history = rt.eval("String(history.length)").expect("history length");
        assert_eq!(rt.value_to_string(&d_history).unwrap(), "3");
        assert_eq!(
            &*fetch.0.borrow(),
            &[
                ("GET".into(), "https://example.com/c.html".into()),
                ("GET".into(), "https://example.com/d.html".into()),
            ]
        );
    }

    /// A request without a document loader or fetch transport cannot replace
    /// the current document or join session history.
    fn location_assign_without_transport_keeps_document<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/a/b.html")
            .expect("base url");
        rt.eval("globalThis.savedDocument = document; location.assign('../missing.html');")
            .expect("assign script");
        let original_realm = rt.top_realm();
        rt.run_event_loop(16).expect("drain failed navigation");
        assert_eq!(rt.top_realm(), original_realm);
        let state = rt
            .eval("[location.href, document.URL, savedDocument === document, history.length].join('|')")
            .expect("current document");
        assert_eq!(
            rt.value_to_string(&state).unwrap(),
            "https://example.com/a/b.html|https://example.com/a/b.html|true|1"
        );
    }

    /// Parsed Text Fragments may drive retained host navigation, but their
    /// `:~:` suffix is not exposed through document or location URL surfaces.
    fn text_fragment_is_hidden_from_script_urls<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/guide#heading:~:text=private%20phrase")
            .expect("base url");
        rt.eval(
            "console.log(document.URL);\
             console.log(location.href);\
             console.log(location.hash);\
             history.pushState({}, '', '#next:~:text=another');\
             console.log(document.URL);\
             console.log(location.href);\
             console.log(location.hash);",
        )
        .expect("text-fragment URL script");
        assert_eq!(
            rt.host().borrow().console,
            vec![
                "https://example.com/guide#heading",
                "https://example.com/guide#heading",
                "#heading",
                "https://example.com/guide#next",
                "https://example.com/guide#next",
                "#next",
            ],
        );
    }

    /// `localStorage` round-trips via the methods and named access, reports
    /// `length` / `key(n)` in insertion order, and supports `in` / `Object.keys`
    /// / `removeItem` / `clear`.
    fn local_storage_round_trips<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.eval(
            "localStorage.setItem('a', '1');\
             localStorage.b = '2';\
             console.log(localStorage.getItem('a') + ',' + localStorage.a + ',' + localStorage.b);\
             console.log(String(localStorage.length));\
             console.log(localStorage.key(0) + ',' + localStorage.key(1) + ',' + (localStorage.key(2) === null));\
             console.log(localStorage.getItem('missing') === null);\
             console.log(('a' in localStorage) + ',' + ('missing' in localStorage));\
             console.log(Object.keys(localStorage).join('|'));\
             localStorage.removeItem('a');\
             console.log((localStorage.getItem('a') === null) + ',' + localStorage.length);\
             localStorage.clear();\
             console.log(String(localStorage.length));",
        )
        .expect("storage script");
        assert_eq!(
            rt.host().borrow().console,
            vec![
                "1,1,2",      // getItem('a'), .a, .b
                "2",          // length
                "a,b,true",   // key(0), key(1), key(2)===null
                "true",       // getItem('missing')===null
                "true,false", // 'a' in / 'missing' in
                "a|b",        // Object.keys (insertion order)
                "true,1",     // getItem('a')===null after remove, length
                "0",          // length after clear
            ],
        );
    }

    /// With a host `StorageProvider` installed, the `localStorage` sinks route to it
    /// (the durable host backing) instead of the in-memory default. (Native session
    /// store 6b.)
    fn local_storage_routes_to_provider<E: ScriptEngine>() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct Stub {
            items: Rc<RefCell<Vec<(String, String)>>>,
        }
        impl crate::StorageProvider for Stub {
            fn get(&self, key: &str) -> Option<String> {
                self.items
                    .borrow()
                    .iter()
                    .find(|(k, _)| k.as_str() == key)
                    .map(|(_, v)| v.clone())
            }
            fn set(&self, key: &str, value: &str) {
                let mut items = self.items.borrow_mut();
                if let Some(entry) = items.iter_mut().find(|(k, _)| k.as_str() == key) {
                    entry.1 = value.to_string();
                } else {
                    items.push((key.to_string(), value.to_string()));
                }
            }
            fn remove(&self, key: &str) {
                self.items.borrow_mut().retain(|(k, _)| k.as_str() != key);
            }
            fn clear(&self) {
                self.items.borrow_mut().clear();
            }
            fn key(&self, index: usize) -> Option<String> {
                self.items.borrow().get(index).map(|(k, _)| k.clone())
            }
            fn length(&self) -> usize {
                self.items.borrow().len()
            }
        }

        let items = Rc::new(RefCell::new(Vec::new()));
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_local_storage_provider(Box::new(Stub {
            items: items.clone(),
        }));
        rt.eval(
            "localStorage.setItem('a', '1');\
             localStorage.setItem('b', '2');\
             console.log(localStorage.getItem('a') + ',' + localStorage.length + ',' + localStorage.key(1));\
             localStorage.removeItem('a');\
             console.log((localStorage.getItem('a') === null) + ',' + localStorage.length);",
        )
        .expect("storage provider script");
        assert_eq!(rt.host().borrow().console, vec!["1,2,b", "true,1"]);
        // The writes landed in the host-backed store, not the in-memory default.
        assert_eq!(*items.borrow(), vec![("b".to_string(), "2".to_string())]);
        assert!(rt.host().borrow().storage.is_empty());
    }

    /// `history` records state + URL across pushState / replaceState, keeps
    /// `length` correct (dropping forward entries on a new push), navigates with
    /// back / forward, and syncs the document URL.
    fn history_navigation<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/a").expect("base url");
        rt.eval(
            "history.pushState({n: 1}, '', '/b');\
             console.log(history.length + ',' + location.pathname + ',' + history.state.n);\
             history.pushState({n: 2}, '', 'c');\
             console.log(history.length + ',' + location.pathname + ',' + history.state.n);\
             history.back();\
             console.log(location.pathname + ',' + history.state.n);\
             history.replaceState({n: 9}, '');\
             console.log(history.length + ',' + location.pathname + ',' + history.state.n);\
             history.pushState({n: 3}, '', '/d');\
             console.log(history.length + ',' + location.pathname);\
             history.forward();\
             console.log(history.length + ',' + location.pathname);\
             console.log(String(history.state));",
        )
        .expect("history script");
        assert_eq!(
            rt.host().borrow().console,
            vec![
                "2,/b,1",          // pushState /b
                "3,/c,2",          // pushState c (relative)
                "/b,1",            // back -> entry 1
                "3,/b,9",          // replaceState (no url) keeps length + url
                "3,/d",            // pushState /d drops the dropped-forward /c entry
                "3,/d",            // forward clamps at the last entry
                "[object Object]", // history.state is the parsed object
            ],
        );
    }

    fn history_structured_state<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/a").expect("base url");
        let result = rt.eval(r#"
            var shared = { n: 7 };
            var input = { first: shared, second: shared, map: new Map(),
                          date: new Date(1700000000000), big: BigInt('9007199254740993') };
            input.self = input;
            input.map.set(shared, input);
            history.pushState(input, '', '/b');
            shared.n = 99;
            var first = history.state, second = history.state;
            first.first.n = 3;
            first !== input && first !== second && first.self === first &&
            first.first === first.second && first.map.get(first.first) === first &&
            first.first.n === 3 && second.first.n === 7 &&
            first.map instanceof Map && first.date instanceof Date &&
            first.date.getTime() === 1700000000000 &&
            first.big === BigInt('9007199254740993')
        "#).expect("structured history");
        assert_eq!(rt.value_to_string(&result).unwrap(), "true");
    }

    fn history_rejects_uncloneable_state<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/a").expect("base url");
        let result = rt.eval(r#"
            var values = [function(){}, Symbol('s'), document.createElement('div'),
                          new MessageChannel().port1];
            var rejected = 0;
            for (var i = 0; i < values.length; i++) {
              try { history.pushState(values[i], '', '/bad'); }
              catch (error) { if (error.name === 'DataCloneError') rejected++; }
            }
            var originalSerialize = __scSerialize, originalDeserialize = __scDeserialize;
            var originalReplace = __historyReplace, originalRead = __historyState;
            __scSerialize = __scDeserialize = function() { throw Error('authored replacement'); };
            __historyReplace = __historyState = function() { throw Error('authored sink'); };
            var trusted;
            try {
              history.replaceState({ n: 4 }, '', '/good');
              trusted = history.state.n === 4;
            }
            finally {
              __scSerialize = originalSerialize; __scDeserialize = originalDeserialize;
              __historyReplace = originalReplace; __historyState = originalRead;
            }
            rejected === values.length && trusted && history.length === 1 &&
            location.pathname === '/good' && history.state.n === 4
        "#).expect("uncloneable history state");
        assert_eq!(rt.value_to_string(&result).unwrap(), "true");
    }

    fn bare_history_moves_into_context<E: ScriptEngine>() {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url("https://example.com/a").expect("base url");
        let result = rt.eval(r#"
            history.pushState({ n: 1 }, '', '/b');
            history.pushState({ n: 2 }, '', '/c');
            var before = history.length === 3 && history.state.n === 2 &&
                         location.href === 'https://example.com/c';
            window.postMessage('initialize context', '*');
            var moved = history.length === 3 && history.state.n === 2 &&
                        location.href === 'https://example.com/c';
            history.back();
            var back = history.length === 3 && history.state.n === 1 &&
                       location.href === 'https://example.com/b';
            history.forward();
            before && moved && back && history.state.n === 2 &&
            location.href === 'https://example.com/c'
        "#).expect("bare history migration");
        assert_eq!(rt.value_to_string(&result).unwrap(), "true");
    }

    #[test]
    fn location_reflects_base_url_on_boa() {
        location_reflects_base_url::<script_engine_boa::BoaEngine>();
    }
    #[test]
    fn local_storage_round_trips_on_boa() {
        local_storage_round_trips::<script_engine_boa::BoaEngine>();
    }
    #[test]
    fn local_storage_routes_to_provider_on_boa() {
        local_storage_routes_to_provider::<script_engine_boa::BoaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn local_storage_routes_to_provider_on_nova() {
        local_storage_routes_to_provider::<script_engine_nova::NovaEngine>();
    }
    #[test]
    fn history_navigation_on_boa() {
        history_navigation::<script_engine_boa::BoaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn history_navigation_on_nova() {
        history_navigation::<script_engine_nova::NovaEngine>();
    }
    #[test]
    fn history_structured_state_on_boa() {
        history_structured_state::<script_engine_boa::BoaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn history_structured_state_on_nova() {
        history_structured_state::<script_engine_nova::NovaEngine>();
    }
    #[test]
    fn history_rejects_uncloneable_state_on_boa() {
        history_rejects_uncloneable_state::<script_engine_boa::BoaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn history_rejects_uncloneable_state_on_nova() {
        history_rejects_uncloneable_state::<script_engine_nova::NovaEngine>();
    }
    #[test]
    fn bare_history_moves_into_context_on_boa() {
        bare_history_moves_into_context::<script_engine_boa::BoaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn bare_history_moves_into_context_on_nova() {
        bare_history_moves_into_context::<script_engine_nova::NovaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn local_storage_round_trips_on_nova() {
        local_storage_round_trips::<script_engine_nova::NovaEngine>();
    }
    #[test]
    fn location_assign_updates_url_on_boa() {
        location_assign_updates_url::<script_engine_boa::BoaEngine>();
    }
    #[test]
    fn location_assign_without_transport_keeps_document_on_boa() {
        location_assign_without_transport_keeps_document::<script_engine_boa::BoaEngine>();
    }
    #[test]
    fn text_fragment_is_hidden_from_script_urls_on_boa() {
        text_fragment_is_hidden_from_script_urls::<script_engine_boa::BoaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn location_reflects_base_url_on_nova() {
        location_reflects_base_url::<script_engine_nova::NovaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn location_assign_updates_url_on_nova() {
        location_assign_updates_url::<script_engine_nova::NovaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn location_assign_without_transport_keeps_document_on_nova() {
        location_assign_without_transport_keeps_document::<script_engine_nova::NovaEngine>();
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn text_fragment_is_hidden_from_script_urls_on_nova() {
        text_fragment_is_hidden_from_script_urls::<script_engine_nova::NovaEngine>();
    }
}
