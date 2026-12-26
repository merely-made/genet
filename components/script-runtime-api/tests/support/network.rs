use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use script_engine_api::ScriptEngine;
use script_runtime_api::{FetchHandler, FetchOutcome, FetchRequest, NoScriptLoader, Runtime};

pub const PAGE: &str = "https://page.test/dir/index.html";

#[derive(Clone)]
pub struct File {
    pub status: u16,
    pub url: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub kind: &'static str,
}

impl File {
    pub fn new(mime: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            url: None,
            headers: vec![("content-type".to_owned(), mime.to_owned())],
            body: body.into(),
            kind: "basic",
        }
    }

    pub fn script(body: &str) -> Self {
        Self::new("text/javascript", body)
    }

    pub fn status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    pub fn mime(mut self, mime: &str) -> Self {
        self.headers[0].1 = mime.to_owned();
        self
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn kind(mut self, kind: &'static str) -> Self {
        self.kind = kind;
        self
    }

    pub fn redirected_to(mut self, url: &str) -> Self {
        self.url = Some(url.to_owned());
        self
    }

    pub fn outcome(&self, requested: &str) -> FetchOutcome {
        FetchOutcome {
            network_error: false,
            status: self.status,
            status_text: String::new(),
            response_type: self.kind.to_owned(),
            url: self.url.clone().unwrap_or_else(|| requested.to_owned()),
            redirected: self.url.is_some(),
            headers: self.headers.clone(),
            body: self.body.clone(),
        }
    }
}

pub struct Network {
    pub files: RefCell<BTreeMap<String, File>>,
    pub requests: RefCell<Vec<(u64, FetchRequest)>>,
    pub cancelled: RefCell<Vec<u64>>,
    pub chunks_wanted: Cell<usize>,
    pub answers_later: Cell<bool>,
    pub answers_when_waited_for: Cell<bool>,
    pub room: Cell<usize>,
}

impl Network {
    pub fn new(files: &[(&str, &str)]) -> Rc<Self> {
        let files = files
            .iter()
            .map(|(url, body)| (resolve(url), File::script(body)))
            .collect();
        Rc::new(Self {
            files: RefCell::new(files),
            requests: RefCell::default(),
            cancelled: RefCell::default(),
            chunks_wanted: Cell::default(),
            answers_later: Cell::default(),
            answers_when_waited_for: Cell::default(),
            room: Cell::new(usize::MAX),
        })
    }

    pub fn serve(&self, url: &str, file: File) {
        self.files.borrow_mut().insert(resolve(url), file);
    }

    pub fn page<E: ScriptEngine>(self: &Rc<Self>) -> Runtime<E> {
        let mut rt = Runtime::<E>::new().expect("runtime");
        rt.set_base_url(PAGE).expect("document URL");
        rt.set_fetch_handler(Box::new(Handler(self.clone())));
        rt.eval("window.log = []; window.addEventListener('error', function(e) { log.push('uncaught ' + e.message); });")
            .expect("log");
        rt
    }

    pub fn open<E: ScriptEngine>(self: &Rc<Self>, html: &str) -> Runtime<E> {
        let mut rt = self.page::<E>();
        rt.parse_document_interleaved(html, &NoScriptLoader);
        rt.run_event_loop(200).expect("tasks");
        rt
    }

    pub fn requested(&self) -> Vec<String> {
        self.requests
            .borrow()
            .iter()
            .map(|(_, request)| {
                let url = request.url.as_str();
                url.strip_prefix("https://page.test/dir/")
                    .unwrap_or(url)
                    .to_owned()
            })
            .collect()
    }

    pub fn request(&self, url: &str) -> FetchRequest {
        let url = resolve(url);
        let requests = self.requests.borrow();
        let found = requests.iter().find(|(_, request)| request.url == url);
        found
            .unwrap_or_else(|| panic!("no request for {url}"))
            .1
            .clone()
    }

    pub fn id(&self, url: &str) -> u64 {
        let url = resolve(url);
        let requests = self.requests.borrow();
        let found = requests.iter().find(|(_, request)| request.url == url);
        found.unwrap_or_else(|| panic!("no request for {url}")).0
    }

    fn outcome(&self, request: &FetchRequest) -> FetchOutcome {
        let url = request.url.split('#').next().unwrap_or_default();
        match self.files.borrow().get(url) {
            Some(file) => file.outcome(&request.url),
            None => FetchOutcome::network_error(),
        }
    }

    pub fn answer<E: ScriptEngine>(&self, rt: &mut Runtime<E>, url: &str) {
        let (id, request) = (self.id(url), self.request(url));
        rt.settle_fetch(id, self.outcome(&request)).expect("settle");
        rt.run_event_loop(50).expect("tasks");
    }
}

pub fn resolve(url: &str) -> String {
    url::Url::parse(PAGE)
        .and_then(|page| page.join(url))
        .expect("test URL")
        .to_string()
}

struct Handler(Rc<Network>);

impl FetchHandler for Handler {
    fn start(&self, id: u64, request: FetchRequest) -> Option<FetchOutcome> {
        let answer = (!self.0.answers_later.get()).then(|| self.0.outcome(&request));
        self.0.requests.borrow_mut().push((id, request));
        self.0.room.set(self.0.room.get() - 1);
        answer
    }

    fn fetch(&self, request: FetchRequest) -> FetchOutcome {
        self.0.outcome(&request)
    }

    fn cancel(&self, id: u64) {
        self.0.cancelled.borrow_mut().push(id);
    }

    fn request_chunk(&self, _id: u64) {
        self.0.chunks_wanted.set(self.0.chunks_wanted.get() + 1);
    }

    fn can_start(&self) -> bool {
        self.0.room.get() > 0
    }

    fn wait(&self, id: u64) -> Option<FetchOutcome> {
        if !self.0.answers_when_waited_for.get() {
            return None;
        }
        let requests = self.0.requests.borrow();
        let (_, request) = requests.iter().find(|(known, _)| *known == id)?;
        Some(self.0.outcome(request))
    }
}

pub fn read<E: ScriptEngine>(rt: &mut Runtime<E>, expr: &str) -> String {
    let value = rt.eval(expr).expect(expr);
    rt.value_to_string(&value).expect("text")
}

pub fn log<E: ScriptEngine>(rt: &mut Runtime<E>) -> String {
    read(rt, "log.splice(0).join(' | ')")
}

pub fn run<E: ScriptEngine>(rt: &mut Runtime<E>, source: &str) -> String {
    rt.eval(source).expect(source);
    rt.run_event_loop(200).expect("tasks");
    log(rt)
}
