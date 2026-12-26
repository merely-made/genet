use encoding_rs::UTF_8;
use genet_host_api::Destination;
use script_engine_api::{CallCx, ModuleError, NativeFn, ScriptEngine};
use serde::{Deserialize, Serialize};
use url::{ParseError, Url};

use super::{FromWorker, WorkerLink, ok_status};
use crate::checkpoint::{self, RunningScript};
use crate::fetch::{FetchOutcome, FetchRequest};
use crate::modules::{Credentials, Exchange, FetchOptions, Held, Loader, Page, Step};
use crate::request_client::{self, Client, is_http};
use crate::scripts::classic::ClassicScript;
use crate::scripts::{self, ScriptResult};
use crate::{HostState, mime, platform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum WorkerType {
    Classic,
    Module,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct WorkerSource {
    pub(crate) url: String,
    pub(crate) kind: WorkerType,
    pub(crate) credentials: Credentials,
    pub(crate) client: Client,
}

pub(super) fn address(host: &HostState, stated: &str) -> Option<String> {
    let base = host
        .document_base_url()
        .and_then(|base| Url::parse(&base).ok());
    match Url::options().base_url(base.as_ref()).parse(stated) {
        Ok(url) => Some(url.into()),
        Err(ParseError::RelativeUrlWithoutBase) if base.is_none() => Some(stated.to_owned()),
        Err(_) => None,
    }
}

pub(super) fn load(page: &Page, source: WorkerSource) {
    let WorkerSource {
        url,
        kind,
        credentials,
        client,
    } = source;
    let parsed = Url::parse(&url);
    let is_local = parsed
        .as_ref()
        .is_ok_and(|url| matches!(url.scheme(), "about" | "blob" | "data"));
    if is_local {
        page.host.borrow_mut().inherited_policy = client.policy.clone();
    }
    match (kind, parsed) {
        (WorkerType::Module, Ok(url)) => page.load_worker(url, credentials, client),
        (WorkerType::Module, Err(error)) => ended(page, Some(format!("{url}: {error}"))),
        (WorkerType::Classic, _) => {
            let options = FetchOptions::default();
            let request = FetchRequest {
                destination: Destination::Worker,
                ..client.script_request(&url, "same-origin", &options, "", None)
            };
            page.begin(Step::Worker(Box::new(Exchange::new(request))));
        },
    }
}

fn final_url(outcome: &FetchOutcome, requested: &str) -> Option<Url> {
    let requested = Url::parse(requested).ok();
    let mut url = Url::parse(&outcome.url)
        .ok()
        .or_else(|| requested.clone())?;
    if url.fragment().is_none() {
        url.set_fragment(requested.as_ref().and_then(Url::fragment));
    }
    Some(url)
}

pub(crate) fn enter(page: &Page, exchange: &Exchange) {
    let Some(outcome) = exchange.outcome().filter(|outcome| !outcome.network_error) else {
        return;
    };
    let url = final_url(outcome, &exchange.request().url);
    let mut host = page.host.borrow_mut();
    if let Some(url) = url {
        host.base_url = Some(platform::script_visible_document_url(url.as_str()));
    }
    host.document_response_headers = outcome.headers.clone();
}

fn is_javascript(outcome: &FetchOutcome, url: Option<&Url>) -> bool {
    mime::of_response(&outcome.headers)
        .or_else(|| mime::of_local_file(url?))
        .is_some_and(|essence| mime::is_javascript(&essence))
}

fn accept(
    outcome: &FetchOutcome,
    requested: &str,
    has_free_type: impl FnOnce(&Url) -> bool,
) -> Result<ClassicScript, String> {
    if outcome.network_error {
        return Err("the request failed".to_owned());
    }
    if !ok_status(outcome) {
        return Err(format!("the server answered {}", outcome.status));
    }
    let url = final_url(outcome, requested);
    if !is_javascript(outcome, url.as_ref()) && !url.as_ref().is_none_or(has_free_type) {
        return Err("its MIME type is not a JavaScript type".to_owned());
    }
    let text = UTF_8.decode_with_bom_removal(&outcome.body).0.into_owned();
    Ok(ClassicScript::answered(
        outcome,
        requested,
        text,
        FetchOptions::default(),
    ))
}

pub(crate) fn settle<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    exchange: Exchange,
) {
    enter(&loader.page, &exchange);
    let requested = exchange.request().url.clone();
    let result = match accept(&exchange.into_outcome(), &requested, |url| !is_http(url)) {
        Ok(script) => ScriptResult::Classic(Box::new(script)),
        Err(reason) => ScriptResult::Missing(format!("{requested}: {reason}")),
    };
    run(loader, result);
}

pub(crate) fn run<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    result: ScriptResult,
) {
    let page = loader.page.clone();
    let failure = {
        let _running = RunningScript::enter(&page.agent);
        start(loader, result)
    };
    checkpoint::clean_up_after_script::<E>(loader.cx, &page.agent);
    ended(&page, failure);
}

fn start<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    result: ScriptResult,
) -> Option<String> {
    let unusable = match result {
        ScriptResult::Missing(reason) => return Some(reason),
        ScriptResult::Module(script) => {
            let error = loader.page.modules().error_to_rethrow(script);
            if error.is_none() {
                scripts::run_module(loader, script);
            }
            error
        },
        ScriptResult::Classic(script) => match scripts::start_classic(loader, &script) {
            Ok(()) => None,
            Err(ModuleError::Unparsed(error)) => Some(Held::new(error)),
            Err(error) => {
                let error = Held::new(loader.thrown(error));
                scripts::report(loader, &script.url, false, &error);
                None
            },
        },
    }?;
    let url = loader.page.host.borrow().base_url.clone();
    let error = unusable.value::<E::Value>();
    let error = loader.cx.value_to_string(error).unwrap_or_default();
    Some(format!("{}: {error}", url.unwrap_or_default()))
}

fn ended(page: &Page, failure: Option<String>) {
    let link = page.host.borrow().worker_link.clone();
    if let Some(link) = link {
        link.borrow_mut().script_ended(failure);
    }
}

impl WorkerLink {
    fn script_ended(&mut self, failure: Option<String>) {
        self.open = failure.is_none();
        if let Some(reason) = failure {
            let _ = self.tx.send(FromWorker::Failed(reason));
            self.closed = true;
            self.notify();
        }
    }
}

pub(super) struct ScriptAddress;

impl<E: ScriptEngine> NativeFn<E> for ScriptAddress {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let stated = cx.arg(0);
        let stated = cx.value_to_string(&stated)?;
        let page = Page::current(cx);
        let address = page.and_then(|page| address(&page.host.borrow(), &stated));
        cx.make_string(&address.unwrap_or_default())
    }
}

fn import(page: &Page, url: &str) -> Option<ClassicScript> {
    let client = Client::of(&page.host.borrow(), page.realm);
    let request = FetchRequest {
        credentials: Credentials::SameOrigin.as_str().to_owned(),
        ..client.script_request(url, "no-cors", &FetchOptions::default(), "", None)
    };
    let outcome = request_client::local_answer(&page.host, &request).or_else(|| {
        let handler = page.host.borrow().fetch.clone();
        handler.map(|handler| handler.fetch_blocking(request))
    })?;
    accept(&outcome, url, |_| false).ok()
}

pub(super) struct ScriptImport;

impl<E: ScriptEngine> NativeFn<E> for ScriptImport {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let url = cx.arg(0);
        let url = cx.value_to_string(&url)?;
        let throw = cx.arg(1);
        let page = Page::current(cx).ok_or_else(|| cx.error("this script has no page"))?;
        let Some(script) = import(&page, &url) else {
            return cx.make_string("refused");
        };
        let mut loader = Loader::<E>::new(cx, page);
        let Err(error) = scripts::start_classic(&mut loader, &script) else {
            return cx.make_string("");
        };
        if script.muted {
            return cx.make_string("refused");
        }
        let error = loader.thrown(error);
        E::call_from_call(cx, &throw, &throw, &[error])?;
        cx.make_string("")
    }
}
