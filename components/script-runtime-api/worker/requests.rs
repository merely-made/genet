use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Instant;

use genet_host_api::Destination;
use script_engine_api::ScriptEngine;
use url::Url;

use super::{FromWorker, ToWorker, WorkerLink, data_url_outcome};
use crate::Runtime;
use crate::fetch::{FetchHandler, FetchOutcome, FetchRequest};
use crate::modules::{Exchange, Page, Step};
use crate::request_client;
use crate::scripts::classic::checked_text;

pub(crate) struct ForWorker {
    worker: usize,
    request: u64,
    pub(crate) exchange: Exchange,
}

impl ForWorker {
    pub(crate) fn answer(self, page: &Page) {
        let outcome = Box::new(self.exchange.into_outcome());
        if let Some(worker) = page.host.borrow().workers.get(self.worker) {
            worker.send(ToWorker::Resource(self.request, outcome));
        }
    }
}

pub(super) enum Ask {
    Request(u64, Box<FetchRequest>),
    Cancel(u64),
    End,
}

pub(super) fn serve(page: &Page, asks: Vec<(usize, Ask)>) -> usize {
    let mut started = 0;
    for (worker, ask) in asks {
        match ask {
            Ask::Request(request, wanted) => {
                started += 1;
                let known = if is_own_request(page, &wanted) {
                    known_source(page, worker, &wanted)
                } else {
                    Some(FetchOutcome::network_error())
                };
                let exchange = match known {
                    Some(outcome) => Exchange::answered(*wanted, outcome),
                    None => Exchange::new(*wanted),
                };
                page.begin(Step::ForWorker(Box::new(ForWorker {
                    worker,
                    request,
                    exchange,
                })));
            },
            Ask::Cancel(request) => page
                .forget_worker_requests(|asked| asked.worker == worker && asked.request == request),
            Ask::End => forget(page, worker),
        }
    }
    started
}

pub(super) fn forget(page: &Page, worker: usize) {
    page.forget_worker_requests(|asked| asked.worker == worker);
    if let Some(worker) = page.host.borrow_mut().workers.get_mut(worker) {
        worker.source = None;
    }
}

fn is_own_request(page: &Page, wanted: &FetchRequest) -> bool {
    let host = page.host.borrow();
    host.base_url.is_none()
        || wanted.origin == "null"
        || wanted.origin == request_client::origin(&host, page.realm)
}

fn known_source(page: &Page, worker: usize, wanted: &FetchRequest) -> Option<FetchOutcome> {
    if wanted.destination != Destination::Worker {
        return None;
    }
    let mut host = page.host.borrow_mut();
    let source = &mut host.workers.get_mut(worker)?.source;
    source.take_if(|source| source.url == wanted.url)
}

pub(crate) fn load_by_address(page: &Page, request: &FetchRequest) -> FetchOutcome {
    let (loader, has_address) = {
        let host = page.host.borrow();
        (host.script_loader.clone(), host.base_url.is_some())
    };
    let is_foreign = has_address
        && Url::parse(&request.url)
            .is_ok_and(|url| url.origin().ascii_serialization() != request.origin);
    let text = loader
        .filter(|_| !is_foreign || request.mode == "no-cors")
        .and_then(|loader| loader.load(&request.url));
    let Some(text) = text else {
        return FetchOutcome::network_error();
    };
    let mut answer = checked_text(&request.url, text);
    if is_foreign {
        answer.response_type = "opaque".to_owned();
    }
    answer
}

pub(super) struct Requests {
    limit: usize,
    waiting: BTreeMap<u64, u64>,
    answers: VecDeque<(u64, FetchOutcome)>,
}

impl Requests {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            waiting: BTreeMap::new(),
            answers: VecDeque::new(),
        }
    }

    pub(super) fn receive(&mut self, request: u64, outcome: FetchOutcome) {
        if let Some(id) = self.waiting.remove(&request) {
            self.answers.push_back((id, outcome));
        }
    }

    fn drop_waiting(&mut self, id: u64) -> Option<u64> {
        let (&request, _) = self.waiting.iter().find(|(_, waiting)| **waiting == id)?;
        self.waiting.remove(&request);
        Some(request)
    }
}

impl WorkerLink {
    fn ask(&mut self, wanted: FetchRequest) -> Option<u64> {
        let request = self.next_req;
        self.next_req += 1;
        let message = FromWorker::Resource(request, Box::new(wanted));
        if self.tx.send(message).is_err() {
            self.terminated = true;
            return None;
        }
        self.notify();
        Some(request)
    }

    fn withdraw(&mut self, request: u64) {
        let _ = self.tx.send(FromWorker::Cancel(request));
        self.notify();
    }

    fn start(&mut self, id: u64, wanted: FetchRequest) -> Option<FetchOutcome> {
        if is_data(&wanted.url) {
            return Some(data_url_outcome(&wanted.url));
        }
        let Some(request) = self.ask(wanted) else {
            return Some(FetchOutcome::network_error());
        };
        self.requests.waiting.insert(request, id);
        None
    }

    fn cancel(&mut self, id: u64) {
        self.requests
            .answers
            .retain(|(answered, _)| *answered != id);
        if let Some(request) = self.requests.drop_waiting(id) {
            self.withdraw(request);
        }
    }

    fn wait_for(&mut self, wanted: FetchRequest) -> FetchOutcome {
        if is_data(&wanted.url) {
            return data_url_outcome(&wanted.url);
        }
        let Some(request) = self.ask(wanted) else {
            return FetchOutcome::network_error();
        };
        let started = Instant::now();
        loop {
            let left = self.resource_timeout.saturating_sub(started.elapsed());
            let received = self.rx.recv_timeout(left);
            if received.is_ok() {
                self.consumed += 1;
            }
            match received {
                Ok(ToWorker::Resource(answered, outcome)) if answered == request => {
                    return *outcome;
                },
                Ok(ToWorker::Terminate) | Err(RecvTimeoutError::Disconnected) => {
                    self.terminated = true;
                    return FetchOutcome::network_error();
                },
                Ok(other) => self.receive(other),
                Err(RecvTimeoutError::Timeout) => {
                    self.withdraw(request);
                    return FetchOutcome::network_error();
                },
            }
        }
    }
}

fn is_data(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
}

pub(super) struct WorkerFetch(pub(super) Rc<RefCell<WorkerLink>>);

impl FetchHandler for WorkerFetch {
    fn start(&self, id: u64, request: FetchRequest) -> Option<FetchOutcome> {
        self.0.borrow_mut().start(id, request)
    }

    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        self.0.borrow_mut().wait_for(request)
    }

    fn cancel(&self, id: u64) {
        self.0.borrow_mut().cancel(id);
    }

    fn can_start(&self) -> bool {
        let requests = &self.0.borrow().requests;
        requests.waiting.len() < requests.limit
    }
}

pub(super) fn deliver<E: ScriptEngine>(
    rt: &mut Runtime<E>,
    link: &Rc<RefCell<WorkerLink>>,
) -> usize {
    let mut delivered = 0;
    loop {
        let answer = {
            let mut link = link.borrow_mut();
            if link.closed() {
                return delivered;
            }
            link.requests.answers.pop_front()
        };
        let Some((id, outcome)) = answer else {
            return delivered;
        };
        delivered += 1;
        if let Err(error) = rt.settle_fetch(id, outcome) {
            rt.report_script_exception(&format!("fetch {id}: {error}"), None);
        }
    }
}

pub(super) fn are_open<E: ScriptEngine>(rt: &Runtime<E>, link: &Rc<RefCell<WorkerLink>>) -> bool {
    let requests = &link.borrow().requests;
    let host = rt.host().borrow();
    !requests.waiting.is_empty()
        || !requests.answers.is_empty()
        || !host.held_fetches.is_empty()
        || !host.modules.held().is_empty()
}

#[cfg(test)]
mod tests {
    use script_engine_boa::BoaEngine;

    use super::*;

    #[derive(Clone, Default)]
    struct Asked(Rc<RefCell<Vec<String>>>);

    impl FetchHandler for Asked {
        fn fetch(&self, request: FetchRequest) -> FetchOutcome {
            self.0.borrow_mut().push(request.origin);
            FetchOutcome::network_error()
        }
    }

    #[test]
    fn a_worker_cannot_ask_as_another_site() {
        let asked = Asked::default();
        let mut rt = Runtime::<BoaEngine>::new().unwrap();
        rt.set_base_url("https://page.test/").unwrap();
        rt.set_fetch_handler(Box::new(asked.clone()));
        let page = Page::of(&rt.agent, rt.top_realm()).unwrap();
        for origin in ["https://other.test", "https://page.test", "null", ""] {
            let wanted = FetchRequest {
                origin: origin.to_owned(),
                ..FetchRequest::plain_get("https://other.test/private")
            };
            serve(&page, vec![(0, Ask::Request(1, Box::new(wanted)))]);
        }
        assert_eq!(*asked.0.borrow(), ["https://page.test", "null"]);
    }
}
