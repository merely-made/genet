use std::cell::RefCell;

use genet_host_api::PageContext;
use script_engine_api::{CallCx, NativeFn, RealmId, ScriptEngine};
use url::Url;

use crate::fetch::{FetchOutcome, FetchRequest, resolve_against};
use crate::platform::location_field;
use crate::{HostState, SharedHost};

const CLIENT: &str = "about:client";

pub(crate) fn origin(host: &HostState, realm: RealmId) -> String {
    let in_tree = host
        .agent
        .upgrade()
        .and_then(|agent| agent.borrow().frames.environment_origin(realm));
    in_tree.unwrap_or_else(|| {
        let page = host
            .base_url
            .as_deref()
            .and_then(|url| Url::parse(url).ok());
        page.map_or_else(
            || "null".to_owned(),
            |page| page.origin().ascii_serialization(),
        )
    })
}

pub(crate) fn asker(host: &HostState, realm: RealmId) -> (String, String) {
    let origin = origin(host, realm);
    let address = location_field(host.shown_address(), "href");
    let is_web = address.starts_with("https://") || address.starts_with("http://");
    let shown = is_web && origin != "null";
    (origin, if shown { address } else { String::new() })
}

pub fn frame_page(visited: &PageContext, host: &HostState, realm: RealmId) -> PageContext {
    let (origin, referrer) = asker(host, realm);
    visited
        .frame(host.asks_as().unwrap_or("about:blank"))
        .with_referrer_policy(host.early_referrer_policy.clone())
        .asking_as(origin, referrer)
}

fn referrer(host: &HostState, origin: &str, stated: &str) -> Option<String> {
    if stated.is_empty() {
        return Some(String::new());
    }
    let base = host.document_base_url();
    let url = Url::parse(&resolve_against(base.as_deref(), stated)).ok()?;
    let own = url.origin().is_tuple() && url.origin().ascii_serialization() == origin;
    Some(if own { url.into() } else { CLIENT.to_owned() })
}

fn is_file(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| url.scheme() == "file")
}

pub(crate) fn local_answer(host: &SharedHost, request: &FetchRequest) -> Option<FetchOutcome> {
    let host = host.borrow();
    if is_file(&request.url) && !host.fallback_base_url().is_some_and(is_file) {
        return Some(FetchOutcome::network_error());
    }
    host.blob_urls.resolve(request)
}

fn with_page<E: ScriptEngine, R>(
    cx: &mut E::CallCx<'_>,
    f: impl FnOnce(&HostState, RealmId) -> R,
) -> Option<R> {
    let realm = cx.current_realm();
    let host = cx.host_data()?.downcast::<RefCell<HostState>>().ok()?;
    let host = host.borrow();
    Some(f(&host, realm))
}

pub(crate) fn current_origin<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> String {
    with_page::<E, _>(cx, origin).unwrap_or_else(|| "null".to_owned())
}

pub(crate) fn of_request<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    stated_referrer: &str,
) -> (String, String) {
    with_page::<E, _>(cx, |host, realm| {
        let (origin, own) = asker(host, realm);
        let referrer = referrer(host, &origin, stated_referrer)
            .filter(|referrer| referrer != CLIENT)
            .unwrap_or(own);
        (origin, referrer)
    })
    .unwrap_or_else(|| ("null".to_owned(), String::new()))
}

pub(crate) struct RequestReferrer;

impl<E: ScriptEngine> NativeFn<E> for RequestReferrer {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let stated = cx.arg(0);
        let stated = cx.value_to_string(&stated)?;
        let known = with_page::<E, _>(cx, |host, realm| {
            referrer(host, &origin(host, realm), &stated)
        });
        cx.make_string(&known.flatten().unwrap_or_default())
    }
}
