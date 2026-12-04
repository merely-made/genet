// SPDX-License-Identifier: MPL-2.0
//! Classic WebDriver transport and document ownership for native scripted Ortet.
mod capabilities;
mod command;
mod input;

use super::*;
use ::webdriver::{
    command::{VoidWebDriverExtensionCommand, WebDriverCommand as Cmd, WebDriverMessage},
    common::WebElement,
    error::{ErrorStatus as Code, WebDriverError, WebDriverResult},
    response::{ValueResponse, WebDriverResponse as Response, WindowRectResponse},
    server::{Session, SessionTeardownKind, WebDriverHandler},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use uuid::Uuid;

type Command = Cmd<VoidWebDriverExtensionCommand>;
type ResultOf<T> = WebDriverResult<T>;
type Reply = Sender<ResultOf<Response>>;
type Page = Box<dyn DocumentSession<Scene>>;
const SCRIPT_BRIDGE: &str = include_str!("webdriver/script.js");
fn error(code: Code, message: impl Into<String>) -> WebDriverError {
    WebDriverError::new(code, message.into())
}
fn value(v: Value) -> Response {
    Response::Generic(ValueResponse(v))
}
fn id() -> String {
    Uuid::new_v4().to_string()
}

pub(super) enum Capture {
    Requested,
    Ready(Result<genet_render_host::RgbaFrame, String>),
}

enum Request {
    Command(Command, Reply),
    Shutdown,
}
struct Transport {
    requests: Sender<Request>,
    wake: winit::event_loop::EventLoopProxy,
}
impl WebDriverHandler for Transport {
    fn handle_command(
        &mut self,
        session: &Option<Session>,
        message: WebDriverMessage,
    ) -> ResultOf<Response> {
        if matches!(message.command, Cmd::Status) {
            return Ok(value(
                json!({"ready": session.is_none(), "message": "Genet WebDriver"}),
            ));
        }
        let (tx, rx) = channel();
        self.requests
            .send(Request::Command(message.command, tx))
            .map_err(|_| error(Code::UnknownError, "Ortet closed"))?;
        self.wake.wake_up();
        rx.recv()
            .map_err(|_| error(Code::UnknownError, "Ortet closed"))?
    }
    fn teardown_session(&mut self, _: SessionTeardownKind) {}
}

impl Drop for Transport {
    fn drop(&mut self) {
        // The HTTP implementation shuts down on SIGTERM / console break. Wake
        // the window loop even if the browser has no active session or timers.
        let _ = self.requests.send(Request::Shutdown);
        self.wake.wake_up();
    }
}

struct ParkedPage {
    engine: Box<dyn SessionEngine<Scene>>,
    wake: ScriptWake,
    session: Page,
    address: String,
    input: input::InputState,
    cursor: (f32, f32),
    modifiers: SessionModifiers,
}
struct Pending {
    reply: Reply,
    deadline: Option<Instant>,
}
struct Resize {
    reply: Reply,
    requested: winit::dpi::PhysicalSize<u32>,
    previous: winit::dpi::PhysicalSize<u32>,
    deadline: Instant,
}
struct Lookup {
    reply: Reply,
    method: &'static str,
    selector: String,
    single: bool,
    deadline: Instant,
}
pub(super) struct Driver {
    requests: Receiver<Request>,
    fetcher: OrtetFetcher,
    active: String,
    selected: bool,
    idle: bool,
    parked: BTreeMap<String, ParkedPage>,
    bridge: String,
    script_ms: Option<u64>,
    page_ms: u64,
    implicit_ms: u64,
    pending: Option<Pending>,
    lookup: Option<Lookup>,
    resize: Option<Resize>,
    input: input::InputState,
}
impl Driver {
    pub(super) fn start(
        port: u16,
        wake: winit::event_loop::EventLoopProxy,
        fetcher: OrtetFetcher,
    ) -> Result<Self, String> {
        let (tx, requests) = channel();
        let listener = ::webdriver::server::start(
            ([127, 0, 0, 1], port).into(),
            vec![url::Host::Domain("localhost".into())],
            vec![],
            Transport { requests: tx, wake },
            vec![],
        )
        .map_err(|e| format!("WebDriver listener: {e}"))?;
        eprintln!("ortet: WebDriver listening on {}", listener.socket);
        // Mozilla's listener joins the HTTP and dispatcher threads when dropped.
        // The standalone driver process owns those threads until shutdown.
        std::thread::Builder::new()
            .name("ortet webdriver listener".into())
            .spawn(move || drop(listener))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            requests,
            fetcher,
            active: id(),
            selected: true,
            idle: false,
            parked: BTreeMap::new(),
            bridge: id(),
            script_ms: Some(30_000),
            page_ms: 300_000,
            implicit_ms: 0,
            pending: None,
            lookup: None,
            resize: None,
            input: Default::default(),
        })
    }
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
            || self.lookup.is_some()
            || self.resize.is_some()
            || self.input.reply.is_some()
    }
    pub(super) fn next_wake(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let command = self
            .waiting()
            .then(|| now + std::time::Duration::from_millis(16));
        self.parked
            .values_mut()
            .filter_map(|p| p.session.pending_work().next_wake(now))
            .chain(command)
            .min()
    }
    pub(super) fn service(&mut self, app: &mut Ortet, events: &dyn ActiveEventLoop) {
        let now_ms = app.start.elapsed().as_secs_f64() * 1000.0;
        for page in self.parked.values_mut() {
            page.session.pump(now_ms);
            if let Some(address) = page.session.current_address() {
                page.address = address;
            }
        }
        self.run_actions(app);
        if self.input.reply.is_some() {
            return;
        }
        if let Some(resize) = self.resize.take() {
            let actual = app.window.as_ref().map(|w| w.surface_size());
            if actual == Some(resize.previous)
                && actual != Some(resize.requested)
                && Instant::now() < resize.deadline
            {
                self.resize = Some(resize);
                return;
            }
            if let Some(size) = actual {
                app.resize_surface(size);
                app.render(events);
            }
            let _ = resize.reply.send(Self::rect(app).map(Response::WindowRect));
        }
        if let Some(lookup) = self.lookup.take() {
            match self.locate(app, &lookup) {
                Ok(None) => {
                    self.lookup = Some(lookup);
                    return;
                },
                Ok(Some(value)) => {
                    let _ = lookup.reply.send(Ok(value));
                },
                Err(e) => {
                    let _ = lookup.reply.send(Err(e));
                },
            }
        }
        if let Some(pending) = self.pending.take() {
            match self.read_result(app) {
                Ok(None)
                    if pending
                        .deadline
                        .is_none_or(|deadline| Instant::now() < deadline) =>
                {
                    self.pending = Some(pending);
                    return;
                },
                Ok(None) => {
                    let _ = pending
                        .reply
                        .send(Err(error(Code::ScriptTimeout, "script deadline elapsed")));
                },
                Ok(Some(res)) => {
                    let _ = pending.reply.send(Ok(value(res)));
                },
                Err(e) => {
                    let _ = pending.reply.send(Err(e));
                },
            }
        }
        while let Ok(request) = self.requests.try_recv() {
            let Request::Command(command, reply) = request else {
                events.exit();
                break;
            };
            let result = self.command(command, app, events, &reply);
            if let Some(result) = result.transpose() {
                let _ = reply.send(result);
            }
            if self.waiting() {
                break;
            }
        }
    }

    fn handles(&self) -> Vec<String> {
        self.parked
            .keys()
            .cloned()
            .chain(std::iter::once(self.active.clone()))
            .collect()
    }
    pub(super) fn page(
        engine: &dyn SessionEngine<Scene>,
        (width, height): (u32, u32),
        address: &str,
    ) -> ResultOf<Page> {
        let mut request = SessionSpawnRequest::new(address).with_viewport(width, height);
        if address == "about:blank" {
            request = request.with_body("<!doctype html><html><head></head><body></body></html>");
        }
        engine
            .spawn(&request)
            .map_err(|e| error(Code::UnknownError, e.to_string()))
    }
    fn switch(&mut self, app: &mut Ortet, handle: &str) -> ResultOf<()> {
        if self.active != handle {
            let next = self
                .parked
                .remove(handle)
                .ok_or_else(|| error(Code::NoSuchWindow, "unknown context"))?;
            app.session.set_hidden(true);
            let previous = ParkedPage {
                engine: std::mem::replace(&mut app.engine, next.engine),
                wake: std::mem::replace(&mut app.wake, next.wake),
                session: std::mem::replace(&mut app.session, next.session),
                address: std::mem::replace(&mut app.address, next.address),
                input: std::mem::replace(&mut self.input, next.input),
                cursor: std::mem::replace(&mut app.cursor, next.cursor),
                modifiers: std::mem::replace(&mut app.modifiers, next.modifiers),
            };
            self.parked
                .insert(std::mem::replace(&mut self.active, handle.into()), previous);
            app.session.set_hidden(false);
            app.last_external_generation = None;
            app.a11y.replace_session();
            app.pointer_captured = false;
            app.present_driver_outcome(&DriverOutcome {
                installed: true,
                address_changed: true,
                ..Default::default()
            });
        }
        self.selected = true;
        Ok(())
    }
    fn evaluate(app: &mut Ortet, source: &str) -> ResultOf<String> {
        if let Some(doc) = app
            .session
            .as_any()
            .downcast_mut::<genet_documents::ScriptedDocumentSession<script_engine_boa::BoaEngine>>(
            )
        {
            return doc
                .document_mut()
                .evaluate_to_string(source)
                .map_err(|e| error(Code::JavascriptError, e));
        }
        #[cfg(all(feature="scripted-nova",target_pointer_width="64"))]
        if let Some(doc) = app.session.as_any().downcast_mut::<genet_documents::ScriptedDocumentSession<script_engine_nova::NovaEngine>>() {
            return doc.document_mut().evaluate_to_string(source).map_err(|e|error(Code::JavascriptError,e));
        }
        Err(error(
            Code::UnsupportedOperation,
            "context has no script realm",
        ))
    }
    fn start_script(
        &self,
        app: &mut Ortet,
        source: &str,
        args: Vec<Value>,
        asynchronous: bool,
    ) -> ResultOf<()> {
        let key = json!(self.bridge);
        let namespace = json!(id());
        let source = format!(
            "({SCRIPT_BRIDGE})({key},{namespace}); globalThis[{key}].start({},{},{asynchronous});",
            json!(source),
            json!(args)
        );
        Self::evaluate(app, &source)?;
        Ok(())
    }
    fn read_result(&self, app: &mut Ortet) -> ResultOf<Option<Value>> {
        let raw = Self::evaluate(app, &format!("globalThis[{}].read()", json!(self.bridge)))?;
        let state: Value =
            serde_json::from_str(&raw).map_err(|e| error(Code::JavascriptError, e.to_string()))?;
        if let Some(kind) = state["error"].as_str() {
            let code = if kind == "stale" {
                Code::StaleElementReference
            } else {
                Code::JavascriptError
            };
            return Err(error(
                code,
                state["message"].as_str().unwrap_or("script failed"),
            ));
        }
        Ok((state["done"] == true).then(|| state["value"].clone()))
    }
    fn script(&self, app: &mut Ortet, source: &str, args: Vec<Value>) -> ResultOf<Value> {
        self.start_script(app, source, args, false)?;
        self.read_result(app)?
            .ok_or_else(|| error(Code::JavascriptError, "expected an immediate result"))
    }
    fn locate(&self, app: &mut Ortet, lookup: &Lookup) -> ResultOf<Option<Response>> {
        let found = self
            .script(
                app,
                &format!(
                    "return Array.from(document.{}(arguments[0]))",
                    lookup.method
                ),
                vec![json!(lookup.selector)],
            )
            .map_err(|e| {
                if e.error == Code::JavascriptError {
                    error(Code::InvalidSelector, e.message.into_owned())
                } else {
                    e
                }
            })?;
        let elements = found
            .as_array()
            .ok_or_else(|| error(Code::UnknownError, "invalid locator result"))?;
        if elements.is_empty() && Instant::now() < lookup.deadline {
            return Ok(None);
        }
        if lookup.single {
            let element = elements
                .first()
                .cloned()
                .ok_or_else(|| error(Code::NoSuchElement, "no matching element"))?;
            return Ok(Some(value(element)));
        }
        Ok(Some(value(found)))
    }
    fn rect(app: &Ortet) -> ResultOf<WindowRectResponse> {
        let win = app
            .window
            .as_ref()
            .ok_or_else(|| error(Code::NoSuchWindow, "window closed"))?;
        let scale = win.scale_factor();
        let position = win
            .outer_position()
            .map(|p| p.to_logical::<i32>(scale))
            .unwrap_or_default();
        let size = win.outer_size().to_logical::<i32>(scale);
        Ok(WindowRectResponse {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        })
    }
}
