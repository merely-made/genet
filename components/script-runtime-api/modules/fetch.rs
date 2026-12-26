use std::rc::Rc;

use genet_host_api::Destination;
use url::Url;

use super::content::Content;
use super::{
    Entry, FetchOptions, ModuleKey, ModuleState, ModuleType, Page, STEP_AS_TASK, ScriptIndex, Step,
    StepId, Waiter,
};
use crate::fetch::{FetchHandler, FetchOutcome, FetchRequest};
use crate::request_client::{self, Client};
use crate::scripts::classic::{ClassicFetch, checked_text};
use crate::worker::requests::{self, ForWorker};
use crate::worker::{data_url_outcome, ok_status};
use crate::{mime, policy};

enum Progress {
    Waiting,
    Started,
    Receiving(FetchOutcome),
    Done(FetchOutcome),
}

pub(crate) struct Exchange {
    request: FetchRequest,
    progress: Progress,
}

impl Exchange {
    pub(crate) fn new(request: FetchRequest) -> Self {
        Self {
            request,
            progress: Progress::Waiting,
        }
    }

    pub(crate) fn answered(request: FetchRequest, outcome: FetchOutcome) -> Self {
        Self {
            request,
            progress: Progress::Done(outcome),
        }
    }

    pub(crate) fn request(&self) -> &FetchRequest {
        &self.request
    }

    pub(crate) fn outcome(&self) -> Option<&FetchOutcome> {
        match &self.progress {
            Progress::Done(outcome) => Some(outcome),
            _ => None,
        }
    }

    pub(crate) fn into_outcome(self) -> FetchOutcome {
        match self.progress {
            Progress::Done(outcome) => outcome,
            _ => FetchOutcome::network_error(),
        }
    }
}

pub(crate) struct ModuleFetch {
    pub(super) key: ModuleKey,
    pub(super) options: FetchOptions,
    pub(super) integrity: String,
    pub(super) exchange: Exchange,
    pub(super) starts_worker: bool,
}

pub(super) struct Want {
    pub(super) key: ModuleKey,
    pub(super) options: FetchOptions,
    pub(super) integrity: String,
    pub(super) referrer: Option<Url>,
    pub(super) outside: Option<Rc<Client>>,
}

pub(super) struct Accepted {
    pub(super) content: Content,
    pub(super) url: Url,
    pub(super) options: FetchOptions,
}

pub(crate) enum Unanswered {
    NotStarted(FetchRequest),
    Started(FetchRequest),
    Receiving(FetchRequest),
}

impl ModuleFetch {
    pub(super) fn accept(self) -> Result<Accepted, String> {
        let Progress::Done(outcome) = self.exchange.progress else {
            return Err("it has no response".to_owned());
        };
        if outcome.network_error {
            return Err("the request failed".to_owned());
        }
        if !ok_status(&outcome) {
            return Err(format!("the server answered {}", outcome.status));
        }
        if !genet_sri::matches(&self.integrity, &outcome.body) {
            return Err("its content does not match its integrity value".to_owned());
        }
        let (requested, kind) = self.key;
        let mut url = Url::parse(&outcome.url).unwrap_or_else(|_| requested.clone());
        let essence = mime::of_response(&outcome.headers).or_else(|| mime::of_local_file(&url));
        let content = Content::of(kind, essence.as_deref(), outcome.body)?;
        let mut options = self.options;
        let policy = outcome
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("referrer-policy"))
            .filter_map(|(_, value)| policy::parse_header(value))
            .next_back();
        if let Some(policy) = policy {
            options.referrer_policy = policy.to_owned();
        }
        if url.fragment().is_none() {
            url.set_fragment(requested.fragment());
        }
        Ok(Accepted {
            content,
            url,
            options,
        })
    }
}

impl Step {
    fn exchange(&self) -> Option<&Exchange> {
        match self {
            Self::Module(fetch) => Some(&fetch.exchange),
            Self::Classic(fetch) => Some(&fetch.exchange),
            Self::Worker(exchange) => Some(exchange),
            Self::ForWorker(asked) => Some(&asked.exchange),
            _ => None,
        }
    }

    fn exchange_mut(&mut self) -> Option<&mut Exchange> {
        match self {
            Self::Module(fetch) => Some(&mut fetch.exchange),
            Self::Classic(fetch) => Some(&mut fetch.exchange),
            Self::Worker(exchange) => Some(exchange),
            Self::ForWorker(asked) => Some(&mut asked.exchange),
            _ => None,
        }
    }
}

impl ModuleState {
    fn exchange_mut(&mut self, id: StepId) -> Option<&mut Exchange> {
        self.steps.get_mut(&id)?.exchange_mut()
    }

    pub(super) fn begin_response(&mut self, id: StepId, head: FetchOutcome) {
        if let Some(exchange) = self.exchange_mut(id) {
            exchange.progress = Progress::Receiving(head);
        }
    }

    pub(super) fn receive(&mut self, id: StepId, bytes: &[u8]) {
        if let Some(Exchange {
            progress: Progress::Receiving(response),
            ..
        }) = self.exchange_mut(id)
        {
            response.body.extend_from_slice(bytes);
        }
    }

    pub(super) fn end_response(&mut self, id: StepId) {
        if let Some(exchange) = self.exchange_mut(id) {
            let received = std::mem::replace(&mut exchange.progress, Progress::Waiting);
            exchange.progress = match received {
                Progress::Receiving(response) => Progress::Done(response),
                _ => Progress::Done(FetchOutcome::network_error()),
            };
        }
    }

    pub(crate) fn answer(&mut self, id: StepId, outcome: FetchOutcome) {
        if let Some(exchange) = self.exchange_mut(id) {
            exchange.progress = Progress::Done(outcome);
        }
    }

    pub(crate) fn classic_fetch(&self, id: StepId) -> Option<&ClassicFetch> {
        match self.steps.get(&id) {
            Some(Step::Classic(fetch)) => Some(fetch),
            _ => None,
        }
    }

    pub(crate) fn answer_with_checked_text(&mut self, id: StepId, text: String) {
        let (integrity, exchange) = match self.steps.get_mut(&id) {
            Some(Step::Classic(fetch)) => (&mut fetch.integrity, &mut fetch.exchange),
            Some(Step::Module(fetch)) => (&mut fetch.integrity, &mut fetch.exchange),
            _ => return,
        };
        integrity.clear();
        exchange.progress = Progress::Done(checked_text(&exchange.request.url, text));
    }

    pub(crate) fn unanswered(&self, id: StepId) -> Option<Unanswered> {
        let exchange = self.steps.get(&id)?.exchange()?;
        let request = exchange.request.clone();
        match exchange.progress {
            Progress::Waiting => Some(Unanswered::NotStarted(request)),
            Progress::Started => Some(Unanswered::Started(request)),
            Progress::Receiving(_) => Some(Unanswered::Receiving(request)),
            Progress::Done(_) => None,
        }
    }

    fn fetches(&self, wanted: impl Fn(&Progress) -> bool) -> Vec<StepId> {
        self.steps
            .iter()
            .filter(|(_, step)| {
                step.exchange()
                    .is_some_and(|exchange| wanted(&exchange.progress))
            })
            .map(|(&id, _)| id)
            .collect()
    }

    pub(crate) fn waiting(&self) -> Vec<StepId> {
        self.fetches(|progress| matches!(progress, Progress::Waiting))
    }

    pub(crate) fn held(&self) -> Vec<StepId> {
        if self.parser_loads {
            return Vec::new();
        }
        self.waiting()
    }

    pub(super) fn in_flight(&self) -> Vec<StepId> {
        self.fetches(|progress| matches!(progress, Progress::Started | Progress::Receiving(_)))
    }

    pub(super) fn take_step(&mut self, id: StepId) -> Option<Step> {
        if self.unanswered(id).is_some() {
            return None;
        }
        self.steps.remove(&id)
    }

    pub(super) fn close_entry(
        &mut self,
        key: ModuleKey,
        script: Option<ScriptIndex>,
    ) -> Vec<Waiter> {
        let entry = match script {
            Some(script) => self.map.insert(key, Entry::Ready(script)),
            None => self.map.remove(&key),
        };
        match entry {
            Some(Entry::Fetching(waiters)) => waiters,
            _ => Vec::new(),
        }
    }
}

impl Page {
    pub(super) fn obtain(&self, want: Want, waiter: Waiter) -> Option<ScriptIndex> {
        {
            let mut modules = self.modules();
            match modules.map.get_mut(&want.key) {
                Some(Entry::Ready(script)) => return Some(*script),
                Some(Entry::Fetching(waiters)) => {
                    waiters.push(waiter);
                    return None;
                },
                None => {
                    let entry = Entry::Fetching(vec![waiter]);
                    modules.map.insert(want.key.clone(), entry);
                },
            }
        }
        let starts_worker = want.outside.is_some() && matches!(waiter, Waiter::Root(_));
        let destination = match want.key.1 {
            ModuleType::JavaScript if want.outside.is_some() => Destination::Worker,
            ModuleType::JavaScript => Destination::Script,
            ModuleType::Json => Destination::Json,
            ModuleType::Text => Destination::Text,
        };
        let mode = if starts_worker { "same-origin" } else { "cors" };
        let (url, options) = (want.key.0.as_str(), &want.options);
        let request = match &want.outside {
            Some(outside) => {
                outside.script_request(url, mode, options, &want.integrity, want.referrer)
            },
            None => self.script_request(url, mode, options, &want.integrity, want.referrer),
        };
        let request = FetchRequest {
            destination,
            ..request
        };
        self.begin(Step::Module(Box::new(ModuleFetch {
            key: want.key,
            options: want.options,
            integrity: want.integrity,
            exchange: Exchange::new(request),
            starts_worker,
        })));
        None
    }

    pub(crate) fn begin(&self, step: Step) {
        let id = self.agent.borrow_mut().modules.next_step();
        self.modules().steps.insert(id, step);
        self.send(id);
    }

    pub(crate) fn start_waiting(&self) {
        while let Some((handler, id, request)) = self.next_held_fetch() {
            if let Some(outcome) = handler.start(id, request) {
                self.queue(Step::Settled(id, outcome), STEP_AS_TASK);
            }
        }
        let held = self.modules().held();
        for id in held {
            if !self.can_start() {
                return;
            }
            self.send(id);
        }
    }

    fn next_held_fetch(&self) -> Option<(Rc<dyn FetchHandler>, u64, FetchRequest)> {
        let mut host = self.host.borrow_mut();
        let handler = host.fetch.clone().filter(|handler| handler.can_start())?;
        let (id, request) = host.held_fetches.pop_front()?;
        Some((handler, id, request))
    }

    fn can_start(&self) -> bool {
        let handler = self.host.borrow().fetch.clone();
        handler.is_some_and(|handler| handler.can_start())
    }

    fn send(&self, id: StepId) {
        let unanswered = self.modules().unanswered(id);
        if let Some(Unanswered::NotStarted(request)) = unanswered {
            let progress = self.start(id, request);
            let mut modules = self.modules();
            if let Some((exchange, progress)) = modules.exchange_mut(id).zip(progress) {
                exchange.progress = progress;
            }
        }
        if self.modules().unanswered(id).is_none() && !self.answer_worker(id) {
            self.wake(id, STEP_AS_TASK);
        }
    }

    pub(super) fn answer_worker(&self, id: StepId) -> bool {
        let asked = {
            let mut modules = self.modules();
            match modules.steps.get(&id) {
                Some(Step::ForWorker(_)) => modules.take_step(id),
                _ => None,
            }
        };
        let Some(Step::ForWorker(asked)) = asked else {
            return false;
        };
        asked.answer(self);
        true
    }

    pub(crate) fn forget_worker_requests(&self, forgotten: impl Fn(&ForWorker) -> bool) {
        let ids: Vec<(StepId, bool)> = {
            let modules = self.modules();
            let steps = modules.steps.iter();
            steps
                .filter_map(|(&id, step)| match step {
                    Step::ForWorker(asked) if forgotten(asked) => {
                        let is_open = !matches!(asked.exchange.progress, Progress::Waiting);
                        Some((id, is_open))
                    },
                    _ => None,
                })
                .collect()
        };
        let handler = self.host.borrow().fetch.clone();
        for (id, is_open) in ids {
            self.modules().steps.remove(&id);
            self.agent.borrow_mut().fetch_realms.remove(&id);
            if let Some(handler) = handler.as_ref().filter(|_| is_open) {
                handler.cancel(id);
            }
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
        let client = Client::of(&self.host.borrow(), self.realm);
        client.script_request(url, mode, options, integrity, referrer)
    }

    fn start(&self, id: StepId, request: FetchRequest) -> Option<Progress> {
        if let Some(outcome) = request_client::local_answer(&self.host, &request) {
            return Some(Progress::Done(outcome));
        }
        let (handler, parser_loads) = {
            let host = self.host.borrow();
            (host.fetch.clone(), host.modules.parser_loads)
        };
        if request.url.starts_with("data:") {
            return Some(Progress::Done(data_url_outcome(&request.url)));
        }
        let Some(handler) = handler else {
            if parser_loads {
                return None;
            }
            return self.load_by_address(id);
        };
        if !handler.can_start() {
            return None;
        }
        self.agent.borrow_mut().fetch_realms.insert(id, self.realm);
        Some(match handler.start(id, request) {
            Some(outcome) => {
                self.agent.borrow_mut().fetch_realms.remove(&id);
                Progress::Done(outcome)
            },
            None => Progress::Started,
        })
    }

    fn load_by_address(&self, id: StepId) -> Option<Progress> {
        let for_worker = match self.modules().steps.get(&id) {
            Some(Step::ForWorker(asked)) => Some(asked.exchange.request().clone()),
            _ => None,
        };
        if let Some(request) = for_worker {
            return Some(Progress::Done(requests::load_by_address(self, &request)));
        }
        let Some(text) = self.text_from_loader(id) else {
            return Some(Progress::Done(FetchOutcome::network_error()));
        };
        self.modules().answer_with_checked_text(id, text);
        None
    }

    fn text_from_loader(&self, id: StepId) -> Option<String> {
        let loader = self.host.borrow().script_loader.clone()?;
        let (url, charset, integrity) = {
            let modules = self.modules();
            let fetch = modules.classic_fetch(id)?;
            (
                fetch.exchange.request.url.clone(),
                fetch.charset.clone(),
                fetch.integrity.clone(),
            )
        };
        loader.load_classic_script(&url, charset.as_deref(), Some(&integrity))
    }
}
