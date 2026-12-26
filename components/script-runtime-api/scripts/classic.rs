use encoding_rs::Encoding;
use layout_dom_api::LayoutDom;
use script_engine_api::ScriptEngine;
use url::Url;

use super::facts::Facts;
use super::{ScriptResult, ready};
use crate::fetch::FetchOutcome;
use crate::modules::{Exchange, FetchOptions, Loader, Page, Step};
use crate::worker::ok_status;
use crate::{NodeId, mime};

pub(crate) struct ClassicScript {
    pub(super) text: String,
    pub(crate) url: String,
    pub(super) base_url: Url,
    pub(super) options: FetchOptions,
    pub(crate) muted: bool,
}

pub(crate) struct ClassicFetch {
    pub(crate) node: NodeId,
    pub(crate) src: String,
    pub(crate) charset: Option<String>,
    pub(crate) integrity: String,
    pub(crate) exchange: Exchange,
    options: FetchOptions,
    fallback: &'static Encoding,
}

pub(crate) fn checked_text(url: &str, text: String) -> FetchOutcome {
    FetchOutcome {
        network_error: false,
        status: 200,
        status_text: "OK".to_owned(),
        response_type: "basic".to_owned(),
        url: url.to_owned(),
        redirected: false,
        headers: vec![(
            "content-type".to_owned(),
            "text/javascript;charset=utf-8".to_owned(),
        )],
        body: text.into_bytes(),
    }
}

impl ClassicScript {
    pub(crate) fn answered(
        outcome: &FetchOutcome,
        requested: &str,
        text: String,
        options: FetchOptions,
    ) -> Self {
        let muted = outcome.response_type == "opaque";
        let url = Url::parse(&outcome.url).or_else(|_| Url::parse(requested));
        let blank = || Url::parse("about:blank").expect("about:blank is a URL");
        Self {
            text,
            url: url
                .as_ref()
                .map_or_else(|_| requested.to_owned(), Url::to_string),
            base_url: url.ok().filter(|_| !muted).unwrap_or_else(blank),
            options,
            muted,
        }
    }

    pub(super) fn inline(page: &Page, facts: Facts) -> Self {
        let base_url = page.base_url();
        let url = page.host.borrow().base_url.clone();
        Self {
            url: url.unwrap_or_else(|| base_url.to_string()),
            base_url,
            options: facts.options(),
            text: facts.text,
            muted: false,
        }
    }
}

impl ClassicFetch {
    pub(super) fn begin(
        page: &Page,
        node: NodeId,
        url: &str,
        facts: Facts,
        supplied: Option<String>,
    ) {
        let options = facts.options();
        let mode = match facts.cross_origin {
            None => "no-cors",
            Some(_) => "cors",
        };
        let integrity = facts.integrity.unwrap_or_default();
        let request = page.script_request(url, mode, &options, &integrity, None);
        let exchange = match supplied {
            Some(text) => Exchange::answered(request, checked_text(url, text)),
            None => Exchange::new(request),
        };
        let document = page.host.borrow().dom.document();
        let encoding = page.host.borrow().dom.document_encoding(document);
        page.begin(Step::Classic(Box::new(Self {
            node,
            src: facts.src.unwrap_or_default(),
            charset: facts.charset,
            integrity,
            exchange,
            options,
            fallback: encoding.map_or(encoding_rs::UTF_8, |known| known.encoding),
        })));
    }

    fn encoding(&self, outcome: &FetchOutcome) -> &'static Encoding {
        mime::charset_of_response(&outcome.headers)
            .and_then(|label| Encoding::for_label(label.as_bytes()))
            .or_else(|| Encoding::for_label(self.charset.as_ref()?.as_bytes()))
            .unwrap_or(self.fallback)
    }

    fn accept(&self, outcome: &FetchOutcome) -> Result<ClassicScript, String> {
        if outcome.network_error {
            return Err("the request failed".to_owned());
        }
        let muted = outcome.response_type == "opaque";
        if !ok_status(outcome) {
            return Err(format!("the server answered {}", outcome.status));
        }
        if genet_sri::is_enforced(&self.integrity) && muted {
            return Err("another site did not allow checking its integrity value".to_owned());
        }
        if !genet_sri::matches(&self.integrity, &outcome.body) {
            return Err("its content does not match its integrity value".to_owned());
        }
        if let Some(reason) = mime::refuses_as_script(&outcome.headers) {
            return Err(reason);
        }
        Ok(ClassicScript::answered(
            outcome,
            &self.exchange.request().url,
            self.encoding(outcome).decode(&outcome.body).0.into_owned(),
            self.options.clone(),
        ))
    }
}

pub(crate) fn settle<'cx, E: ScriptEngine + 'cx>(
    loader: &mut Loader<'_, 'cx, E>,
    fetch: ClassicFetch,
) {
    let result = match fetch.exchange.outcome() {
        Some(outcome) => fetch.accept(outcome),
        None => Err("it has no response".to_owned()),
    };
    let result = match result {
        Ok(script) => ScriptResult::Classic(Box::new(script)),
        Err(reason) => ScriptResult::Missing(format!("{}: {reason}", fetch.exchange.request().url)),
    };
    ready(loader, fetch.node, result);
}
