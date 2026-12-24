use genet_host_api::Destination;
use url::Url;

use super::content::Content;
use super::{
    Entry, FetchOptions, ModuleKey, ModuleState, ModuleType, Page, STEP_AS_TASK, ScriptIndex, Step,
    StepId, Waiter,
};
use crate::fetch::{FetchOutcome, FetchRequest};
use crate::worker::{data_url_outcome, ok_status};
use crate::{mime, policy, request_client};

pub(super) enum Progress {
    Waiting,
    Started,
    Receiving(FetchOutcome),
    Done(FetchOutcome),
}

pub(super) struct ModuleFetch {
    pub(super) key: ModuleKey,
    pub(super) options: FetchOptions,
    pub(super) integrity: String,
    pub(super) request: FetchRequest,
    pub(super) progress: Progress,
}

pub(super) struct Want {
    pub(super) key: ModuleKey,
    pub(super) options: FetchOptions,
    pub(super) integrity: String,
    pub(super) referrer: Option<Url>,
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

fn is_http(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

impl ModuleFetch {
    pub(super) fn accept(self) -> Result<Accepted, String> {
        let Progress::Done(outcome) = self.progress else {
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

impl ModuleState {
    fn fetch_mut(&mut self, id: StepId) -> Option<&mut ModuleFetch> {
        match self.steps.get_mut(&id) {
            Some(Step::Fetch(fetch)) => Some(fetch),
            _ => None,
        }
    }

    pub(super) fn begin_response(&mut self, id: StepId, head: FetchOutcome) {
        if let Some(fetch) = self.fetch_mut(id) {
            fetch.progress = Progress::Receiving(head);
        }
    }

    pub(super) fn receive(&mut self, id: StepId, bytes: &[u8]) {
        if let Some(ModuleFetch {
            progress: Progress::Receiving(response),
            ..
        }) = self.fetch_mut(id)
        {
            response.body.extend_from_slice(bytes);
        }
    }

    pub(super) fn end_response(&mut self, id: StepId) {
        if let Some(fetch) = self.fetch_mut(id) {
            let received = std::mem::replace(&mut fetch.progress, Progress::Waiting);
            fetch.progress = match received {
                Progress::Receiving(response) => Progress::Done(response),
                _ => Progress::Done(FetchOutcome::network_error()),
            };
        }
    }

    pub(crate) fn answer(&mut self, id: StepId, outcome: FetchOutcome) {
        if let Some(fetch) = self.fetch_mut(id) {
            fetch.progress = Progress::Done(outcome);
        }
    }

    pub(crate) fn unanswered(&self, id: StepId) -> Option<Unanswered> {
        let Some(Step::Fetch(fetch)) = self.steps.get(&id) else {
            return None;
        };
        let request = fetch.request.clone();
        match fetch.progress {
            Progress::Waiting => Some(Unanswered::NotStarted(request)),
            Progress::Started => Some(Unanswered::Started(request)),
            Progress::Receiving(_) => Some(Unanswered::Receiving(request)),
            Progress::Done(_) => None,
        }
    }

    fn fetches(&self, wanted: impl Fn(&Progress) -> bool) -> Vec<StepId> {
        self.steps
            .iter()
            .filter(|(_, step)| matches!(step, Step::Fetch(fetch) if wanted(&fetch.progress)))
            .map(|(&id, _)| id)
            .collect()
    }

    pub(crate) fn waiting(&self) -> Vec<StepId> {
        self.fetches(|progress| matches!(progress, Progress::Waiting))
    }

    pub(crate) fn holds_fetches(&self) -> bool {
        !self.parser_loads && !self.waiting().is_empty()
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
        let request = self.request(&want);
        let id = self.agent.borrow_mut().modules.next_step();
        self.modules().steps.insert(
            id,
            Step::Fetch(Box::new(ModuleFetch {
                key: want.key,
                options: want.options,
                integrity: want.integrity,
                request: request.clone(),
                progress: Progress::Waiting,
            })),
        );
        self.send(id, request);
        None
    }

    pub(crate) fn start_waiting(&self) {
        let waiting = self.modules().waiting();
        for id in waiting {
            if !self.can_start() {
                return;
            }
            let request = self
                .modules()
                .fetch_mut(id)
                .map(|fetch| fetch.request.clone());
            if let Some(request) = request {
                self.send(id, request);
            }
        }
    }

    fn can_start(&self) -> bool {
        let handler = self.host.borrow().fetch.clone();
        handler.is_some_and(|handler| handler.can_start())
    }

    fn send(&self, id: StepId, request: FetchRequest) {
        let progress = self.start(id, request);
        let done = matches!(progress, Progress::Done(_));
        if let Some(fetch) = self.modules().fetch_mut(id) {
            fetch.progress = progress;
        }
        if done {
            self.wake(id, STEP_AS_TASK);
        }
    }

    fn request(&self, want: &Want) -> FetchRequest {
        let host = self.host.borrow();
        let (origin, page) = request_client::asker(&host, self.realm);
        let plain = FetchRequest {
            origin,
            destination: match want.key.1 {
                ModuleType::JavaScript => Destination::Script,
                ModuleType::Json => Destination::Json,
                ModuleType::Text => Destination::Text,
            },
            ..FetchRequest::plain_get(want.key.0.as_str())
        };
        if !is_http(&want.key.0) {
            return plain;
        }
        let policy = policy::document_policy(&host);
        let own = &want.options.referrer_policy;
        FetchRequest {
            credentials: want.options.credentials.as_str().to_owned(),
            integrity: want.integrity.clone(),
            referrer: match &want.referrer {
                Some(importer) if is_http(importer) => importer.to_string(),
                Some(_) => String::new(),
                None => page,
            },
            referrer_policy: if own.is_empty() {
                policy.referrer_policy
            } else {
                own.clone()
            },
            upgrade_insecure_requests: policy.upgrade_insecure_requests,
            block_all_mixed_content: policy.block_all_mixed_content,
            ..plain
        }
    }

    fn start(&self, id: StepId, request: FetchRequest) -> Progress {
        if let Some(outcome) = request_client::local_answer(&self.host, &request) {
            return Progress::Done(outcome);
        }
        let (handler, parser_loads) = {
            let host = self.host.borrow();
            (host.fetch.clone(), host.modules.parser_loads)
        };
        if request.url.starts_with("data:") {
            return Progress::Done(data_url_outcome(&request.url));
        }
        let Some(handler) = handler else {
            return if parser_loads {
                Progress::Waiting
            } else {
                Progress::Done(FetchOutcome::network_error())
            };
        };
        if !handler.can_start() {
            return Progress::Waiting;
        }
        self.agent.borrow_mut().fetch_realms.insert(id, self.realm);
        match handler.start(id, request) {
            Some(outcome) => {
                self.agent.borrow_mut().fetch_realms.remove(&id);
                Progress::Done(outcome)
            },
            None => Progress::Started,
        }
    }
}
