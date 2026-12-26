use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, Runtime, ScriptResourceLoader};

use crate::ResourceFetcher;
use genet_host_api::{
    Destination, DocumentFetchKind, DocumentFetchResult, PageContext, ResourceFetchEvent,
    ResourceFetchResponse, ResourceFetchStream,
};

mod fetch_queue;
use fetch_queue::FetchQueue;

#[derive(Clone, Default)]
pub struct ScriptWake {
    state: Arc<Mutex<WakeState>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptWakeEvent {
    Wake {
        source: &'static str,
        generation: u64,
        resource: Option<String>,
    },
    Stale {
        source: &'static str,
        generation: u64,
        active_generation: u64,
        resource: Option<String>,
    },
}

struct WakeState {
    callback: Option<Arc<dyn Fn(ScriptWakeEvent) + Send + Sync>>,
    pending: Option<ScriptWakeEvent>,
    live_generations: BTreeSet<u64>,
}

impl Default for WakeState {
    fn default() -> Self {
        Self {
            callback: None,
            pending: None,
            live_generations: BTreeSet::new(),
        }
    }
}

impl ScriptWake {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_callback(&self, callback: impl Fn(ScriptWakeEvent) + Send + Sync + 'static) {
        let callback: Arc<dyn Fn(ScriptWakeEvent) + Send + Sync> = Arc::new(callback);
        let should_wake = {
            let mut state = self.state.lock().expect("script wake mutex poisoned");
            state.callback = Some(Arc::clone(&callback));
            state.pending.clone()
        };
        if let Some(event) = should_wake {
            callback(event);
        }
    }

    fn wake(&self, source: &'static str, generation: u64) {
        self.wake_with_resource(source, generation, None);
    }

    fn wake_with_resource(&self, source: &'static str, generation: u64, resource: Option<String>) {
        let callback = {
            let mut state = self.state.lock().expect("script wake mutex poisoned");
            state.pending = Some(ScriptWakeEvent::Wake {
                source,
                generation,
                resource: resource.clone(),
            });
            state.callback.clone()
        };
        if let Some(callback) = callback {
            callback(ScriptWakeEvent::Wake {
                source,
                generation,
                resource,
            });
        }
    }

    pub fn notify_worker_for(&self, generation: u64) {
        let active = self.active_generation();
        if active != generation {
            self.stale("worker", generation, active, None);
            return;
        }
        self.wake("worker", generation);
    }

    pub fn notify_worker_resource(&self, generation: u64, resource: String) {
        self.notify_source("worker", generation, Some(resource));
    }

    fn notify_source(&self, source: &'static str, generation: u64, resource: Option<String>) {
        let active = self.active_generation();
        if active == generation {
            self.wake_with_resource(source, generation, resource);
        } else {
            self.stale(source, generation, active, resource);
        }
    }

    fn stale(
        &self,
        source: &'static str,
        generation: u64,
        active_generation: u64,
        resource: Option<String>,
    ) {
        let callback = self
            .state
            .lock()
            .expect("script wake mutex poisoned")
            .callback
            .clone();
        if let Some(callback) = callback {
            callback(ScriptWakeEvent::Stale {
                source,
                generation,
                active_generation,
                resource,
            });
        }
    }

    fn register_generation(&self, generation: u64) {
        let mut state = self.state.lock().expect("script wake mutex poisoned");
        state.live_generations.insert(generation);
    }

    fn unregister_generation(&self, generation: u64) {
        let dispatch = {
            let mut state = self.state.lock().expect("script wake mutex poisoned");
            let previous = state
                .live_generations
                .iter()
                .next_back()
                .copied()
                .unwrap_or(0);
            state.live_generations.remove(&generation);
            let active = state
                .live_generations
                .iter()
                .next_back()
                .copied()
                .unwrap_or(0);
            if previous == generation && active != 0 {
                let event = ScriptWakeEvent::Wake {
                    source: "generation",
                    generation: active,
                    resource: None,
                };
                state.pending = Some(event.clone());
                state.callback.clone().map(|callback| (callback, event))
            } else {
                None
            }
        };
        if let Some((callback, event)) = dispatch {
            callback(event);
        }
    }

    pub fn take_pending(&self) -> bool {
        let mut state = self.state.lock().expect("script wake mutex poisoned");
        state.pending.take().is_some()
    }

    pub fn active_generation(&self) -> u64 {
        self.state
            .lock()
            .expect("script wake mutex poisoned")
            .live_generations
            .iter()
            .next_back()
            .copied()
            .unwrap_or(0)
    }
}

enum QueuedFetch {
    Buffered {
        id: u64,
        outcome: FetchOutcome,
    },
    Streaming {
        id: u64,
        requested_url: Arc<str>,
        event: ResourceFetchEvent,
    },
}

impl QueuedFetch {
    fn id(&self) -> u64 {
        match self {
            Self::Buffered { id, .. } | Self::Streaming { id, .. } => *id,
        }
    }
}

struct OpenStream {
    control: Option<Arc<dyn ResourceFetchStream>>,
    awaiting: bool,
}

#[derive(Default)]
struct CompletionState {
    closed: bool,
    queue: VecDeque<QueuedFetch>,
    buffering: BTreeSet<u64>,
    streams: BTreeMap<u64, OpenStream>,
}

impl CompletionState {
    fn take(&mut self, id: u64) -> Option<QueuedFetch> {
        let index = self.queue.iter().position(|fetch| fetch.id() == id)?;
        self.queue.remove(index)
    }

    fn is_open(&self, id: u64) -> bool {
        self.buffering.contains(&id) || self.streams.contains_key(&id)
    }
}

#[derive(Default)]
struct Completions {
    state: Mutex<CompletionState>,
    arrived: Condvar,
}

impl Completions {
    fn lock(&self) -> MutexGuard<'_, CompletionState> {
        self.state.lock().expect("script resource mutex poisoned")
    }

    fn wait<'a>(&self, state: MutexGuard<'a, CompletionState>) -> MutexGuard<'a, CompletionState> {
        self.arrived
            .wait(state)
            .expect("script resource mutex poisoned")
    }
}

struct BridgeState {
    fetcher: Arc<dyn ResourceFetcher + Send + Sync>,
    completions: Arc<Completions>,
    queue: Arc<FetchQueue>,
    closed: AtomicBool,
    wake: ScriptWake,
    generation: u64,
}

impl BridgeState {
    fn lock_completions(&self) -> MutexGuard<'_, CompletionState> {
        self.completions.lock()
    }
}

impl Drop for BridgeState {
    fn drop(&mut self) {
        if !*self.closed.get_mut() {
            self.wake.unregister_generation(self.generation);
        }
        self.queue.withdraw_all();
    }
}

struct PageAnswer {
    bridge: Weak<BridgeState>,
    id: u64,
    url: String,
    outcome: Option<FetchOutcome>,
}

impl PageAnswer {
    fn give(mut self, outcome: FetchOutcome) {
        self.outcome = Some(outcome);
    }
}

impl Drop for PageAnswer {
    fn drop(&mut self) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        let outcome = self.outcome.take();
        let mut completions = bridge.lock_completions();
        let late = completions.closed && outcome.is_some();
        let wanted = completions.buffering.remove(&self.id);
        if wanted {
            completions.queue.push_back(QueuedFetch::Buffered {
                id: self.id,
                outcome: outcome.unwrap_or_else(FetchOutcome::network_error),
            });
        }
        drop(completions);
        if wanted || late {
            bridge.completions.arrived.notify_all();
            let url = std::mem::take(&mut self.url);
            bridge
                .wake
                .notify_source("fetch", bridge.generation, Some(url));
        }
    }
}

struct WorkerAnswer {
    bridge: Weak<BridgeState>,
    url: String,
    outcome: Option<FetchOutcome>,
    complete: Option<Box<dyn FnOnce(FetchOutcome) + Send>>,
}

impl WorkerAnswer {
    fn give(mut self, outcome: FetchOutcome) {
        self.outcome = Some(outcome);
    }
}

impl Drop for WorkerAnswer {
    fn drop(&mut self) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        let outcome = self.outcome.take();
        if !bridge.closed.load(Ordering::Acquire) {
            if let Some(complete) = self.complete.take() {
                complete(outcome.unwrap_or_else(FetchOutcome::network_error));
            }
        } else if outcome.is_some() {
            let active = bridge.wake.active_generation();
            let url = std::mem::take(&mut self.url);
            bridge
                .wake
                .stale("worker", bridge.generation, active, Some(url));
        }
    }
}

#[derive(Clone)]
pub struct ScriptResourceBridge {
    state: Arc<BridgeState>,
    page: Option<Arc<PageContext>>,
}

impl ScriptResourceBridge {
    pub fn for_page(&self, page: PageContext) -> Self {
        Self {
            state: Arc::clone(&self.state),
            page: Some(Arc::new(page)),
        }
    }

    fn placed(&self, request: &FetchRequest) -> FetchRequest {
        match &self.page {
            Some(page) => page.place(request.clone()),
            None => request.clone(),
        }
    }

    pub fn new<F>(fetcher: F, wake: ScriptWake) -> Self
    where
        F: ResourceFetcher + Send + Sync + 'static,
    {
        Self::new_with_generation(fetcher, wake, 0)
    }

    pub fn new_with_generation<F>(fetcher: F, wake: ScriptWake, generation: u64) -> Self
    where
        F: ResourceFetcher + Send + Sync + 'static,
    {
        let queue = FetchQueue::new(fetcher.max_concurrent_fetches());
        wake.register_generation(generation);
        Self {
            page: None,
            state: Arc::new(BridgeState {
                fetcher: Arc::new(fetcher),
                completions: Arc::default(),
                queue,
                closed: AtomicBool::new(false),
                wake,
                generation,
            }),
        }
    }

    pub fn wake(&self) -> ScriptWake {
        self.state.wake.clone()
    }

    pub fn generation(&self) -> u64 {
        self.state.generation
    }

    pub fn has_pending(&self) -> bool {
        let completions = self.state.lock_completions();
        !self.state.queue.is_idle()
            || !completions.buffering.is_empty()
            || !completions.queue.is_empty()
            || completions.streams.values().any(|stream| stream.awaiting)
    }

    pub fn close(&self) {
        if self.state.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.state.wake.unregister_generation(self.state.generation);
        let mut completions = self.state.lock_completions();
        completions.closed = true;
        completions.queue.clear();
        completions.buffering.clear();
        let streams = std::mem::take(&mut completions.streams);
        drop(completions);
        self.state.completions.arrived.notify_all();
        self.state.queue.withdraw_all();
        drop(streams);
    }

    pub fn pump<E: ScriptEngine>(&self, runtime: &mut Runtime<E>) -> Result<usize, String> {
        let completions = {
            let mut queue = self.state.lock_completions();
            queue.queue.drain(..).collect::<Vec<_>>()
        };
        if self.state.closed.load(Ordering::Acquire) {
            return Ok(0);
        }
        let count = completions.len();
        let mut failures = Vec::new();
        for completion in completions {
            let (id, result) = match completion {
                QueuedFetch::Buffered { id, outcome } => (id, runtime.settle_fetch(id, outcome)),
                QueuedFetch::Streaming {
                    id,
                    requested_url,
                    event,
                } => {
                    let mut state = self.state.lock_completions();
                    if !state.streams.contains_key(&id) {
                        continue;
                    }
                    let terminal = matches!(
                        event,
                        ResourceFetchEvent::Settle(_)
                            | ResourceFetchEvent::Close
                            | ResourceFetchEvent::Error
                    );
                    let finished = if terminal {
                        state.streams.remove(&id)
                    } else {
                        None
                    };
                    drop(state);
                    drop(finished);
                    let result = match event {
                        ResourceFetchEvent::Settle(response) => runtime.settle_fetch(
                            id,
                            Self::response_outcome(&requested_url, response),
                        ),
                        ResourceFetchEvent::Start(response) => runtime.start_stream(
                            id,
                            Self::response_outcome(&requested_url, Some(response)),
                        ),
                        ResourceFetchEvent::Chunk(bytes) => runtime.push_chunk(id, &bytes),
                        ResourceFetchEvent::Close => runtime.close_stream(id),
                        ResourceFetchEvent::Error => runtime.error_stream(id),
                    };
                    if result.is_err() && !terminal {
                        self.cancel(id);
                    }
                    (id, result)
                },
            };
            if let Err(error) = result {
                failures.push(format!("fetch {id}: {error}"));
            }
        }
        if failures.is_empty() {
            Ok(count)
        } else {
            Err(failures.join("; "))
        }
    }

    fn outcome(&self, request: &FetchRequest) -> FetchOutcome {
        let (fetcher, page) = (self.state.fetcher.as_ref(), self.page.as_deref());
        let response = crate::script_fetch::response(fetcher, page, &self.placed(request));
        Self::response_outcome(&request.url, response)
    }

    pub(crate) fn response_outcome(
        requested_url: &str,
        response: Option<ResourceFetchResponse>,
    ) -> FetchOutcome {
        match response {
            Some(response) => {
                let mut headers = response.headers;
                if !headers
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                {
                    if let Some(content_type) = response.content_type {
                        headers.push(("content-type".into(), content_type));
                    }
                }
                FetchOutcome {
                    network_error: false,
                    status: response.status,
                    status_text: response.status_text,
                    response_type: response.response_type,
                    redirected: response.redirected || response.final_url != requested_url,
                    url: response.final_url,
                    headers,
                    body: response.bytes,
                }
            },
            None => FetchOutcome::network_error(),
        }
    }

    fn start_stream(&self, id: u64, request: &FetchRequest) -> bool {
        let mut completions = self.state.lock_completions();
        completions.streams.insert(
            id,
            OpenStream {
                control: None,
                awaiting: true,
            },
        );
        drop(completions);

        let mailbox = Arc::downgrade(&self.state.completions);
        let wake = self.state.wake.clone();
        let generation = self.state.generation;
        let requested_url: Arc<str> = Arc::from(request.url.as_str());
        let control = self.state.fetcher.start_streaming_fetch(
            request,
            Box::new(move |event| {
                let Some(mailbox) = mailbox.upgrade() else {
                    return;
                };
                let mut completions = mailbox.lock();
                let Some(stream) = completions.streams.get_mut(&id) else {
                    return;
                };
                stream.awaiting = false;
                completions.queue.push_back(QueuedFetch::Streaming {
                    id,
                    requested_url: Arc::clone(&requested_url),
                    event,
                });
                drop(completions);
                mailbox.arrived.notify_all();
                wake.notify_source("fetch", generation, Some(requested_url.to_string()));
            }),
        );

        let started = control.is_some();
        let mut completions = self.state.lock_completions();
        if let Some(stream) = completions.streams.get_mut(&id) {
            stream.control = control;
        }
        if !started {
            completions.streams.remove(&id);
        }
        started
    }
}

impl Drop for ScriptResourceBridge {
    fn drop(&mut self) {
        if Arc::strong_count(&self.state) == 1 {
            self.close();
        }
    }
}

impl ResourceFetcher for ScriptResourceBridge {
    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        match &self.page {
            Some(_) => self.fetch_response(url).map(|response| response.bytes),
            None => self.state.fetcher.fetch(url),
        }
    }

    fn max_concurrent_fetches(&self) -> usize {
        self.state.queue.limit()
    }

    fn fetch_request(
        &self,
        request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        self.state.fetcher.fetch_request(&self.placed(request))
    }

    fn answers_requests(&self) -> bool {
        self.state.fetcher.answers_requests()
    }

    fn fetch_document(
        &self,
        request: &FetchRequest,
        kind: DocumentFetchKind,
    ) -> DocumentFetchResult {
        if self.state.closed.load(Ordering::Acquire) {
            return DocumentFetchResult::Failed;
        }
        self.state
            .fetcher
            .fetch_document(&self.placed(request), kind)
    }

    fn fetch_response(&self, url: &str) -> Option<genet_host_api::ResourceResponse> {
        self.fetch_for(url, Destination::Empty)
    }

    fn fetch_for(
        &self,
        url: &str,
        destination: Destination,
    ) -> Option<genet_host_api::ResourceResponse> {
        match &self.page {
            Some(page) => self.fetch_for_page(url, destination, page),
            None => self.state.fetcher.fetch_for(url, destination),
        }
    }

    fn fetch_for_page(
        &self,
        url: &str,
        destination: Destination,
        page: &PageContext,
    ) -> Option<genet_host_api::ResourceResponse> {
        self.state.fetcher.fetch_for_page(url, destination, page)
    }
}

impl FetchHandler for ScriptResourceBridge {
    fn start(&self, id: u64, request: FetchRequest) -> Option<FetchOutcome> {
        if self.state.closed.load(Ordering::Acquire) {
            return Some(FetchOutcome::network_error());
        }
        let request = self.placed(&request);
        if self.start_stream(id, &request) {
            return None;
        }
        self.state.lock_completions().buffering.insert(id);
        let answer = PageAnswer {
            bridge: Arc::downgrade(&self.state),
            id,
            url: request.url.clone(),
            outcome: None,
        };
        let fetcher = Arc::clone(&self.state.fetcher);
        let page = self.page.clone();
        self.state.queue.submit(Some(id), move |slot| {
            let page = page.as_deref();
            let response = crate::script_fetch::response(fetcher.as_ref(), page, &request);
            drop(slot);
            answer.give(Self::response_outcome(&request.url, response));
        });
        None
    }

    fn cancel(&self, id: u64) {
        let mut completions = self.state.lock_completions();
        completions.buffering.remove(&id);
        completions.queue.retain(|answer| answer.id() != id);
        let stream = completions.streams.remove(&id);
        drop(completions);
        self.state.queue.withdraw(id);
        drop(stream);
    }

    fn request_chunk(&self, id: u64) {
        let mut completions = self.state.lock_completions();
        let Some(stream) = completions.streams.get_mut(&id) else {
            return;
        };
        if stream.awaiting {
            return;
        }
        let control = stream.control.clone();
        stream.awaiting = true;
        drop(completions);
        if let Some(control) = control {
            control.request_chunk();
        }
    }

    fn wait(&self, id: u64) -> Option<FetchOutcome> {
        if cfg!(target_arch = "wasm32") {
            return None;
        }
        let mut received: Option<FetchOutcome> = None;
        loop {
            let mut completions = self.state.lock_completions();
            let arrival = loop {
                if completions.closed {
                    return Some(FetchOutcome::network_error());
                }
                match completions.take(id) {
                    Some(arrival) => break arrival,
                    None if completions.is_open(id) => {
                        completions = self.state.completions.wait(completions);
                    },
                    None => return received.map(|_| FetchOutcome::network_error()),
                }
            };
            drop(completions);
            let (requested_url, event) = match arrival {
                QueuedFetch::Buffered { outcome, .. } => return Some(outcome),
                QueuedFetch::Streaming {
                    requested_url,
                    event,
                    ..
                } => (requested_url, event),
            };
            let end = match event {
                ResourceFetchEvent::Start(response) => {
                    received = Some(Self::response_outcome(&requested_url, Some(response)));
                    None
                },
                ResourceFetchEvent::Chunk(bytes) => {
                    if let Some(received) = &mut received {
                        received.body.extend_from_slice(&bytes);
                    }
                    None
                },
                ResourceFetchEvent::Settle(response) => {
                    Some(Self::response_outcome(&requested_url, response))
                },
                ResourceFetchEvent::Close => {
                    Some(received.take().unwrap_or_else(FetchOutcome::network_error))
                },
                ResourceFetchEvent::Error => Some(FetchOutcome::network_error()),
            };
            match end {
                Some(outcome) => {
                    self.cancel(id);
                    return Some(outcome);
                },
                None => self.request_chunk(id),
            }
        }
    }

    fn fetch_iframe(&self, request: FetchRequest) -> Option<FetchOutcome> {
        match ResourceFetcher::fetch_document(self, &request, DocumentFetchKind::Iframe) {
            DocumentFetchResult::Unsupported => None,
            DocumentFetchResult::Response(response) => {
                Some(Self::response_outcome(&request.url, Some(response)))
            },
            DocumentFetchResult::Failed => Some(FetchOutcome::network_error()),
        }
    }

    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        self.outcome(&request)
    }
}

impl ScriptResourceLoader for ScriptResourceBridge {
    fn load(&self, url: &str) -> Option<String> {
        let response = ResourceFetcher::fetch_response(self, url)?;
        String::from_utf8(response.bytes).ok()
    }

    fn load_document(&self, url: &str) -> Option<FetchOutcome> {
        Some(if self.state.closed.load(Ordering::Acquire) {
            FetchOutcome::network_error()
        } else {
            self.outcome(&FetchRequest {
                destination: Destination::Iframe,
                ..FetchRequest::plain_get(url)
            })
        })
    }

    fn load_classic_script(
        &self,
        url: &str,
        charset: Option<&str>,
        integrity: Option<&str>,
    ) -> Option<String> {
        if self.state.closed.load(Ordering::Acquire) {
            return None;
        }
        let bytes = self.state.fetcher.fetch(url)?;
        if !genet_sri::matches(integrity.unwrap_or_default(), &bytes) {
            return None;
        }
        let encoding = charset
            .and_then(|label| encoding_rs::Encoding::for_label(label.trim().as_bytes()))
            .unwrap_or(encoding_rs::UTF_8);
        Some(encoding.decode(&bytes).0.into_owned())
    }

    fn start(
        &self,
        _id: u64,
        request: FetchRequest,
        complete: Box<dyn FnOnce(FetchOutcome) + Send>,
    ) -> Option<FetchRequest> {
        if self.state.closed.load(Ordering::Acquire) {
            complete(FetchOutcome::network_error());
            return None;
        }
        let request = self.placed(&request);
        let answer = WorkerAnswer {
            bridge: Arc::downgrade(&self.state),
            url: request.url.clone(),
            outcome: None,
            complete: Some(complete),
        };
        let fetcher = Arc::clone(&self.state.fetcher);
        self.state.queue.submit(None, move |slot| {
            let response = fetcher.fetch_request(&request);
            answer.give(Self::response_outcome(&request.url, response));
            drop(slot);
        });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genet_host_api::{ResourceFetchResponse, ResourceResponse};
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    fn known_http_fixture(response: ResourceResponse) -> ResourceFetchResponse {
        let headers = response
            .content_type
            .as_ref()
            .map(|value| vec![("content-type".into(), value.clone())])
            .unwrap_or_default();
        ResourceFetchResponse {
            final_url: response.final_url,
            content_type: response.content_type,
            bytes: response.bytes,
            status: 200,
            status_text: "OK".into(),
            headers,
            response_type: "basic".into(),
            redirected: false,
        }
    }

    #[derive(Clone)]
    struct BlockingHost {
        calls: Arc<AtomicUsize>,
        entered: mpsc::Sender<()>,
        gate: Arc<(Mutex<bool>, Condvar)>,
    }

    impl ResourceFetcher for BlockingHost {
        fn fetch(&self, _: &str) -> Option<Vec<u8>> {
            None
        }

        fn max_concurrent_fetches(&self) -> usize {
            1
        }

        fn fetch_request(&self, request: &FetchRequest) -> Option<ResourceFetchResponse> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.entered.send(()).unwrap();
            let (lock, changed) = &*self.gate;
            let released = lock.lock().unwrap();
            let (released, _) = changed
                .wait_timeout_while(released, std::time::Duration::from_secs(3), |open| !*open)
                .unwrap();
            if !*released {
                return None;
            }
            Some(known_http_fixture(ResourceResponse::new(
                request.url.clone(),
                b"ok".to_vec(),
            )))
        }
    }

    fn blocking_host() -> (BlockingHost, mpsc::Receiver<()>) {
        let (entered, receiver) = mpsc::channel();
        (
            BlockingHost {
                calls: Arc::new(AtomicUsize::new(0)),
                entered,
                gate: Arc::new((Mutex::new(false), Condvar::new())),
            },
            receiver,
        )
    }

    fn release(host: &BlockingHost) {
        let (lock, changed) = &*host.gate;
        *lock.lock().unwrap() = true;
        changed.notify_all();
    }

    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

    #[test]
    fn page_fetches_past_the_limit_wait_for_their_turn() {
        let (host, entered) = blocking_host();
        let (woke_tx, woke_rx) = mpsc::channel();
        let wake = ScriptWake::new();
        wake.set_callback(move |_| {
            let _ = woke_tx.send(());
        });
        let bridge = ScriptResourceBridge::new(host.clone(), wake);
        let start = |id: u64| {
            let request = FetchRequest::plain_get(format!("https://fixture.test/{id}"));
            FetchHandler::start(&bridge, id, request)
        };
        for id in 1..=5 {
            assert!(start(id).is_none());
        }
        entered.recv_timeout(PATIENCE).unwrap();
        assert_eq!(host.calls.load(Ordering::Acquire), 1);
        FetchHandler::cancel(&bridge, 1);
        FetchHandler::cancel(&bridge, 3);
        release(&host);
        for _ in 0..3 {
            woke_rx.recv_timeout(PATIENCE).unwrap();
        }
        assert_eq!(host.calls.load(Ordering::Acquire), 4);
        let mut runtime = Runtime::<script_engine_boa::BoaEngine>::new().unwrap();
        assert!(bridge.has_pending());
        assert_eq!(bridge.pump(&mut runtime).unwrap(), 3);
        assert!(!bridge.has_pending());
        bridge.close();
        assert!(start(6).unwrap().network_error);
        assert!(!bridge.has_pending());
        assert!(woke_rx.try_recv().is_err());
    }

    #[test]
    fn worker_fetches_past_the_limit_wait_for_their_turn() {
        let (host, entered) = blocking_host();
        let bridge = ScriptResourceBridge::new(host.clone(), ScriptWake::new());
        let (completed, answers) = mpsc::channel();
        for id in 1..=3 {
            let completed = completed.clone();
            let started = ScriptResourceLoader::start(
                &bridge,
                id,
                FetchRequest::plain_get(format!("https://fixture.test/{id}")),
                Box::new(move |outcome| completed.send((id, outcome.network_error)).unwrap()),
            );
            assert!(started.is_none());
        }
        entered.recv_timeout(PATIENCE).unwrap();
        assert!(answers.try_recv().is_err());
        assert_eq!(host.calls.load(Ordering::Acquire), 1);
        release(&host);
        for id in 1..=3 {
            assert_eq!(answers.recv_timeout(PATIENCE).unwrap(), (id, false));
        }
        assert_eq!(host.calls.load(Ordering::Acquire), 3);
    }

    #[test]
    fn waiting_fetches_end_with_their_page() {
        let (host, entered) = blocking_host();
        let wake = ScriptWake::new();
        let bridge = ScriptResourceBridge::new_with_generation(host.clone(), wake.clone(), 1);
        for id in 1..=3 {
            let request = FetchRequest::plain_get(format!("https://fixture.test/{id}"));
            assert!(FetchHandler::start(&bridge, id, request).is_none());
        }
        entered.recv_timeout(PATIENCE).unwrap();
        assert_eq!(wake.active_generation(), 1);
        drop(bridge);
        assert_eq!(wake.active_generation(), 0);
        release(&host);
        assert!(entered.recv_timeout(std::time::Duration::from_millis(50)).is_err());
        assert_eq!(host.calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn a_fetcher_that_panics_answers_with_a_network_error() {
        struct Panics;
        impl ResourceFetcher for Panics {
            fn fetch(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
            fn fetch_request(&self, _: &FetchRequest) -> Option<ResourceFetchResponse> {
                panic!("injected fetcher failure")
            }
        }
        let bridge = ScriptResourceBridge::new(Panics, ScriptWake::new());
        let request = FetchRequest::plain_get("https://fixture.test/fail");
        assert!(FetchHandler::start(&bridge, 1, request).is_none());
        let start = std::time::Instant::now();
        while bridge.state.lock_completions().queue.is_empty() {
            assert!(start.elapsed() < PATIENCE);
            std::thread::yield_now();
        }
        let mut runtime = Runtime::<script_engine_boa::BoaEngine>::new().unwrap();
        assert_eq!(bridge.pump(&mut runtime).unwrap(), 1);
        assert!(!bridge.has_pending());
    }

    #[derive(Clone)]
    struct Fixture {
        calls: Arc<AtomicUsize>,
    }

    impl ResourceFetcher for Fixture {
        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            self.fetch_response(url).map(|r| r.bytes)
        }

        fn fetch_response(&self, _url: &str) -> Option<ResourceResponse> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Some(
                ResourceResponse::new("https://final.test/script.js", b"x".to_vec())
                    .with_content_type("text/javascript"),
            )
        }

        fn fetch_request(&self, request: &FetchRequest) -> Option<ResourceFetchResponse> {
            request
                .is_plain_get()
                .then(|| self.fetch_response(&request.url))
                .flatten()
                .map(known_http_fixture)
        }
    }

    fn product_bridge_redirect_identity<E: ScriptEngine>() {
        #[derive(Clone)]
        struct Redirecting(Arc<Mutex<Vec<String>>>);
        impl ResourceFetcher for Redirecting {
            fn fetch(&self, url: &str) -> Option<Vec<u8>> {
                self.fetch_response(url).map(|r| r.bytes)
            }
            fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
                self.0.lock().unwrap().push(url.into());
                let final_url = if url == "https://origin.test/requested.html" {
                    "https://final.test/final.html"
                } else {
                    url
                };
                Some(
                    ResourceResponse::new(final_url, b"<p id=mark>redirected</p>".to_vec())
                        .with_content_type("text/html"),
                )
            }
            fn fetch_request(&self, request: &FetchRequest) -> Option<ResourceFetchResponse> {
                request
                    .is_plain_get()
                    .then(|| self.fetch_response(&request.url))
                    .flatten()
                    .map(known_http_fixture)
            }
        }
        fn read<E: ScriptEngine>(runtime: &mut Runtime<E>, code: &str) -> String {
            let value = runtime.eval(code).unwrap();
            runtime.value_to_string(&value).unwrap()
        }
        let requests = Arc::new(Mutex::new(Vec::new()));
        let bridge = ScriptResourceBridge::new(Redirecting(requests.clone()), ScriptWake::new());
        let mut runtime = Runtime::<E>::new().unwrap();
        runtime
            .set_base_url("https://origin.test/start.html")
            .unwrap();
        runtime.set_fetch_handler(Box::new(bridge.clone()));
        runtime.set_script_resource_loader(Box::new(bridge));
        runtime.parse_document_interleaved("<p>start</p>", &script_runtime_api::NoScriptLoader);
        runtime.run_event_loop(100).unwrap();
        let window = runtime.eval("window").unwrap();
        runtime
            .engine_mut()
            .set_global_in_realm(script_engine_api::MAIN_REALM, "held", &window)
            .unwrap();
        runtime
            .eval("location.href='https://origin.test/requested.html'")
            .unwrap();
        runtime.run_event_loop(100).unwrap();
        assert_eq!(
            read(&mut runtime, "location.href"),
            "https://final.test/final.html"
        );
        assert_eq!(
            read(&mut runtime, "document.URL"),
            "https://final.test/final.html"
        );
        assert_eq!(
            read(&mut runtime, "document.documentURI"),
            "https://final.test/final.html"
        );
        assert_eq!(read(&mut runtime, "location.origin"), "https://final.test");
        assert_eq!(
            read(&mut runtime, "document.getElementById('mark').textContent"),
            "redirected"
        );
        let window = runtime.eval("window").unwrap();
        runtime
            .engine_mut()
            .set_global_in_realm(script_engine_api::MAIN_REALM, "current", &window)
            .unwrap();
        let value = runtime.engine_mut().eval("String(held===current)").unwrap();
        assert_eq!(runtime.value_to_string(&value).unwrap(), "true");
        assert_eq!(
            &*requests.lock().unwrap(),
            &["https://origin.test/requested.html"]
        );
        runtime.eval("history.back()").unwrap();
        runtime.run_event_loop(100).unwrap();
        assert_eq!(
            read(&mut runtime, "location.href"),
            "https://origin.test/start.html"
        );
        runtime.eval("history.forward()").unwrap();
        runtime.run_event_loop(100).unwrap();
        assert_eq!(
            read(&mut runtime, "document.URL"),
            "https://final.test/final.html"
        );
        assert_eq!(
            read(&mut runtime, "location.href"),
            "https://final.test/final.html"
        );
        assert_eq!(
            &*requests.lock().unwrap(),
            &[
                "https://origin.test/requested.html",
                "https://origin.test/start.html",
                "https://final.test/final.html"
            ]
        );
    }
    #[test]
    fn boa_product_bridge_redirect_identity() {
        product_bridge_redirect_identity::<script_engine_boa::BoaEngine>();
    }
    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn nova_product_bridge_redirect_identity() {
        product_bridge_redirect_identity::<script_engine_nova::NovaEngine>();
    }

    fn product_bridge_metadata_retains_document<E: ScriptEngine>() {
        #[derive(Clone)]
        struct Metadata {
            status: u16,
            calls: Arc<Mutex<Vec<genet_host_api::ResourceRequest>>>,
        }
        impl ResourceFetcher for Metadata {
            fn fetch(&self, _: &str) -> Option<Vec<u8>> {
                panic!("metadata load downgraded to source-only loader")
            }
            fn fetch_request(
                &self,
                request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                self.calls.lock().unwrap().push(request.clone());
                if self.status == 0 {
                    return None;
                }
                let mut response = genet_host_api::ResourceFetchResponse {
                    final_url: "https://final.test/final.html".into(),
                    content_type: None,
                    bytes: b"<p>replacement</p>".to_vec(),
                    status: 200,
                    status_text: "OK".into(),
                    headers: Vec::new(),
                    response_type: "basic".into(),
                    redirected: false,
                };
                response.status = self.status;
                if self.status == 1 {
                    response.response_type = "error".into();
                }
                Some(response)
            }
        }
        struct Unrelated;
        impl FetchHandler for Unrelated {
            fn fetch(&self, _: FetchRequest) -> FetchOutcome {
                panic!("document loader failure fell through to unrelated fetch handler")
            }
        }
        for status in [204, 205, 0, 1] {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let bridge = ScriptResourceBridge::new(
                Metadata {
                    status,
                    calls: calls.clone(),
                },
                ScriptWake::new(),
            );
            let mut runtime = Runtime::<E>::new().unwrap();
            runtime
                .set_base_url("https://origin.test/start.html")
                .unwrap();
            runtime.set_fetch_handler(Box::new(Unrelated));
            runtime.set_script_resource_loader(Box::new(bridge));
            runtime.parse_document_interleaved("<p id=original>original</p><script>var lifecycle=[];addEventListener('pagehide',function(){lifecycle.push('pagehide')});addEventListener('unload',function(){lifecycle.push('unload')})</script>", &script_runtime_api::NoScriptLoader);
            runtime.run_event_loop(100).unwrap();
            let outgoing = runtime.top_realm();
            runtime
                .eval("location.href='https://origin.test/requested.html'")
                .unwrap();
            runtime.run_event_loop(100).unwrap();
            assert_eq!(
                runtime.top_realm(),
                outgoing,
                "status {status} retains document"
            );
            for (expression, expected) in [
                ("location.href", "https://origin.test/start.html"),
                (
                    "document.getElementById('original').textContent",
                    "original",
                ),
                ("lifecycle.join(',')", ""),
                ("history.length", "1"),
            ] {
                let value = runtime.eval(expression).unwrap();
                assert_eq!(runtime.value_to_string(&value).unwrap(), expected);
            }
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].url, "https://origin.test/requested.html");
            assert_eq!(calls[0].method, "GET");
            assert_eq!(calls[0].mode, "cors");
            assert_eq!(calls[0].credentials, "same-origin");
            assert!(calls[0].referrer.is_empty());
            assert!(calls[0].referrer_policy.is_empty());
            assert!(calls[0].body.is_none());
            assert!(calls[0].headers.is_empty());
        }
    }
    #[test]
    fn boa_product_bridge_metadata_retains_document() {
        product_bridge_metadata_retains_document::<script_engine_boa::BoaEngine>();
    }
    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn nova_product_bridge_metadata_retains_document() {
        product_bridge_metadata_retains_document::<script_engine_nova::NovaEngine>();
    }

    fn fixture_request(method: &str) -> FetchRequest {
        FetchRequest {
            method: method.into(),
            ..FetchRequest::plain_get("https://origin.test/script.js")
        }
    }

    #[test]
    fn rich_request_preserves_bytes_policies_and_response_metadata() {
        #[derive(Clone)]
        struct Recording(Arc<Mutex<Vec<genet_host_api::ResourceRequest>>>);
        impl ResourceFetcher for Recording {
            fn fetch(&self, _: &str) -> Option<Vec<u8>> {
                panic!("rich request downgraded")
            }
            fn fetch_request(
                &self,
                request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                self.0.lock().unwrap().push(request.clone());
                let mut response = genet_host_api::ResourceFetchResponse {
                    final_url: "https://final.test/posted".into(),
                    content_type: None,
                    bytes: b"accepted".to_vec(),
                    status: 200,
                    status_text: "OK".into(),
                    headers: Vec::new(),
                    response_type: "basic".into(),
                    redirected: false,
                };
                response.status = 201;
                response.status_text = "Created".into();
                response.response_type = "cors".into();
                response.redirected = true;
                response.headers = vec![("x-result".into(), "created".into())];
                Some(response)
            }
        }
        let requests = Arc::new(Mutex::new(Vec::new()));
        let bridge = ScriptResourceBridge::new(Recording(requests.clone()), ScriptWake::new());
        let mut request = fixture_request("POST");
        request.body = Some(vec![0, 128, 255]);
        request.headers = vec![("Content-Type".into(), "application/octet-stream".into())];
        request.cache = "no-store".into();
        request.redirect = "manual".into();
        request.mode = "navigate".into();
        request.referrer = "https://origin.test/form".into();
        request.referrer_policy = "origin".into();
        request.credentials = "include".into();
        request.integrity = "sha256-example".into();
        let outcome = FetchHandler::fetch(&bridge, request);
        let requests = requests.lock().unwrap();
        let request = &requests[0];
        assert_eq!(requests.len(), 1);
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "https://origin.test/script.js");
        assert_eq!(request.body.as_deref(), Some(&[0, 128, 255][..]));
        assert_eq!(
            request.headers,
            [("Content-Type".into(), "application/octet-stream".into())]
        );
        assert_eq!(request.cache, "no-store");
        assert_eq!(request.redirect, "manual");
        assert_eq!(request.mode, "navigate");
        assert_eq!(request.referrer, "https://origin.test/form");
        assert_eq!(request.referrer_policy, "origin");
        assert_eq!(request.credentials, "include");
        assert_eq!(request.integrity, "sha256-example");
        assert_eq!(outcome.status, 201);
        assert_eq!(outcome.status_text, "Created");
        assert_eq!(outcome.response_type, "cors");
        assert!(outcome.redirected);
        assert_eq!(outcome.url, "https://final.test/posted");
        assert_eq!(outcome.headers, [("x-result".into(), "created".into())]);
        assert_eq!(outcome.body, b"accepted");
    }

    #[test]
    fn url_only_host_refuses_rich_requests_without_claiming_http_success() {
        struct UrlOnly(Arc<AtomicUsize>);
        impl ResourceFetcher for UrlOnly {
            fn fetch_request(
                &self,
                _request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }

            fn fetch(&self, _: &str) -> Option<Vec<u8>> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Some(b"legacy".to_vec())
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let bridge = ScriptResourceBridge::new(UrlOnly(calls.clone()), ScriptWake::new());
        let outcome = FetchHandler::fetch(
            &bridge,
            FetchRequest {
                method: "POST".into(),
                headers: vec![("content-type".into(), "application/octet-stream".into())],
                body: Some(vec![0, 128, 255]),
                mode: "navigate".into(),
                referrer: "https://origin.test/form".into(),
                referrer_policy: "origin".into(),
                credentials: "include".into(),
                ..FetchRequest::plain_get("https://origin.test/submit")
            },
        );
        assert!(
            outcome.network_error,
            "URL-only host cannot serve a POST as GET"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert!(
            FetchHandler::fetch(&bridge, fixture_request("GET")).network_error,
            "URL-only bytes do not establish HTTP status or response policy"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn async_mapping_preserves_final_url_and_content_type() {
        let bridge = ScriptResourceBridge::new(
            Fixture {
                calls: Arc::new(AtomicUsize::new(0)),
            },
            ScriptWake::new(),
        );
        let outcome = FetchHandler::fetch(&bridge, fixture_request("GET"));
        assert_eq!(outcome.url, "https://final.test/script.js");
        assert!(outcome.redirected);
        assert_eq!(
            outcome.headers,
            [("content-type".to_owned(), "text/javascript".to_owned())]
        );
        assert_eq!(outcome.body, b"x");
    }

    #[test]
    fn classic_script_loading_checks_integrity_and_stops_after_close() {
        let calls = Arc::new(AtomicUsize::new(0));
        let bridge = ScriptResourceBridge::new(
            Fixture {
                calls: Arc::clone(&calls),
            },
            ScriptWake::new(),
        );
        let url = "https://origin.test/script.js";
        assert_eq!(
            bridge.load_classic_script(
                url,
                None,
                Some("sha256-LXEWQrcmsEQBYnyp+6wy9chTD7GQPMTbAiWHF5IaSIE="),
            ),
            Some("x".to_owned())
        );
        assert_eq!(
            bridge.load_classic_script(
                url,
                None,
                Some("sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            ),
            None
        );
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        bridge.close();
        assert_eq!(bridge.load_classic_script(url, None, None), None);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn classic_script_loading_decodes_the_declared_charset() {
        struct Latin1Script;
        impl ResourceFetcher for Latin1Script {
            fn fetch_request(
                &self,
                _request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }

            fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
                Some(vec![0xe9])
            }
        }
        let bridge = ScriptResourceBridge::new(Latin1Script, ScriptWake::new());
        assert_eq!(
            bridge
                .load_classic_script("https://origin.test/script.js", Some("windows-1252"), None,),
            Some("é".to_owned())
        );
    }

    #[test]
    fn wake_callback_is_called_for_deferred_completion() {
        let wake = ScriptWake::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        wake.set_callback(move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
        });
        wake.wake("fetch", 0);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(wake.take_pending());
        assert!(!wake.take_pending());
    }

    #[test]
    fn close_discards_queued_completions() {
        let bridge = ScriptResourceBridge::new(
            Fixture {
                calls: Arc::new(AtomicUsize::new(0)),
            },
            ScriptWake::new(),
        );
        bridge
            .state
            .lock_completions()
            .queue
            .push_back(QueuedFetch::Buffered {
                id: 1,
                outcome: FetchOutcome::network_error(),
            });
        assert!(bridge.has_pending());
        bridge.close();
        assert!(!bridge.has_pending());
    }

    #[test]
    fn failed_replacement_restores_the_previous_generation() {
        let wake = ScriptWake::new();
        let events = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&events);
        wake.set_callback(move |event| observed.lock().unwrap().push(event));
        let first = ScriptResourceBridge::new_with_generation(
            Fixture {
                calls: Arc::new(AtomicUsize::new(0)),
            },
            wake.clone(),
            1,
        );
        let replacement = ScriptResourceBridge::new_with_generation(
            Fixture {
                calls: Arc::new(AtomicUsize::new(0)),
            },
            wake.clone(),
            2,
        );
        wake.notify_source("fetch", 1, Some("https://old.test/data".to_owned()));
        replacement.close();
        assert_eq!(wake.active_generation(), 1);
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(ScriptWakeEvent::Wake {
                source: "generation",
                generation: 1,
                resource: None,
            })
        ));
        drop(first);
    }

    #[test]
    fn overlapping_failed_spawns_leave_the_latest_live_generation_active() {
        let wake = ScriptWake::new();
        let fixture = || Fixture {
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let first = ScriptResourceBridge::new_with_generation(fixture(), wake.clone(), 1);
        let second = ScriptResourceBridge::new_with_generation(fixture(), wake.clone(), 2);
        let third = ScriptResourceBridge::new_with_generation(fixture(), wake.clone(), 3);
        second.close();
        assert_eq!(wake.active_generation(), 3);
        third.close();
        assert_eq!(wake.active_generation(), 1);
        drop(first);
    }
}
