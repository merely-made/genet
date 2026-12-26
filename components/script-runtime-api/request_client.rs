use std::cell::RefCell;

use genet_host_api::{Destination, PageContext};
use script_engine_api::{CallCx, NativeFn, RealmId, ScriptEngine};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::fetch::{FetchOutcome, FetchRequest, resolve_against};
use crate::modules::{Credentials, FetchOptions};
use crate::platform::location_field;
use crate::policy::{DocumentPolicy, document_policy};
use crate::{HostState, SharedHost};

const CLIENT: &str = "about:client";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Client {
    pub(crate) origin: String,
    pub(crate) referrer: String,
    pub(crate) policy: DocumentPolicy,
}

impl Client {
    pub(crate) fn of(host: &HostState, realm: RealmId) -> Self {
        let (origin, referrer) = asker(host, realm);
        Self {
            origin,
            referrer,
            policy: document_policy(host),
        }
    }

    pub(crate) fn script_request(
        &self,
        url: &str,
        mode: &str,
        options: &FetchOptions,
        integrity: &str,
        referrer: Option<Url>,
    ) -> FetchRequest {
        let plain = FetchRequest {
            origin: self.origin.clone(),
            destination: Destination::Script,
            ..FetchRequest::plain_get(url)
        };
        if !Url::parse(url).is_ok_and(|url| is_http(&url)) {
            return plain;
        }
        let credentials = match mode {
            "no-cors" => Credentials::Include,
            _ => options.credentials,
        };
        FetchRequest {
            mode: mode.to_owned(),
            credentials: credentials.as_str().to_owned(),
            referrer: match referrer {
                Some(importer) if is_http(&importer) => importer.into(),
                Some(_) => String::new(),
                None => self.referrer.clone(),
            },
            referrer_policy: if options.referrer_policy.is_empty() {
                self.policy.referrer_policy.clone()
            } else {
                options.referrer_policy.clone()
            },
            integrity: integrity.to_owned(),
            upgrade_insecure_requests: self.policy.upgrade_insecure_requests,
            block_all_mixed_content: self.policy.block_all_mixed_content,
            ..plain
        }
    }
}

pub(crate) fn is_http(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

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
    let answer = host.blob_urls.resolve(request)?;
    let is_passed_on = answer.network_error && host.worker_link.is_some();
    (!is_passed_on).then_some(answer)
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
