// SPDX-License-Identifier: MPL-2.0
//! Classic commands for an admitted client on the native event loop.

use super::*;
use ::webdriver::{
    capabilities::CapabilitiesMatching,
    common::{FrameId, LocatorStrategy},
    response::{CloseWindowResponse, NewSessionResponse, NewWindowResponse},
};
use base64::Engine as _;

impl Driver {
    pub(super) fn command(
        &mut self,
        command: Command,
        app: &mut Ortet,
        events: &dyn ActiveEventLoop,
        reply: &Reply,
    ) -> ResultOf<Option<Response>> {
        let asynchronous = matches!(command, Cmd::ExecuteAsyncScript(_));
        let single = matches!(command, Cmd::FindElement(_));
        let res = match command {
            Cmd::NewSession(parameters) => {
                let caps = parameters
                    .match_browser(&mut capabilities::OrtetCapabilities)?
                    .ok_or_else(|| {
                        error(
                            Code::SessionNotCreated,
                            "requested capabilities are unavailable",
                        )
                    })?;
                if caps
                    .get("pageLoadStrategy")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s != "normal")
                {
                    return Err(error(
                        Code::SessionNotCreated,
                        "Ortet supports the normal page load strategy",
                    ));
                }
                if self.idle {
                    let page = Self::page(app.engine.as_ref(), app.logical_size(), "about:blank")?;
                    let outcome = app.session_driver().install(page, "about:blank".into());
                    app.present_driver_outcome(&outcome);
                    self.idle = false;
                }
                self.bridge = id();
                self.script_ms = Some(30_000);
                self.page_ms = 300_000;
                self.implicit_ms = 0;
                if let Some(t) = caps.get("timeouts") {
                    if let Some(s) = t.get("script") {
                        self.script_ms = s.as_u64();
                    }
                    if let Some(n) = t["pageLoad"].as_u64() {
                        self.page_ms = n;
                    }
                    if let Some(n) = t["implicit"].as_u64() {
                        self.implicit_ms = n;
                    }
                }
                Response::NewSession(NewSessionResponse::new(
                    id(),
                    json!({"browserName":"genet","browserVersion":env!("CARGO_PKG_VERSION"),"platformName":std::env::consts::OS,"setWindowRect":true,"acceptInsecureCerts":false,"pageLoadStrategy":"normal","timeouts":self.timeouts()}),
                ))
            },
            Cmd::DeleteSession => {
                self.parked.clear();
                self.active = id();
                self.selected = true;
                self.idle = true;
                self.input = Default::default();
                app.modifiers = Default::default();
                app.cursor = (0.0, 0.0);
                // A closed session owns no script realm. Park a static blank page
                // until the next client requests a fresh scripted browsing context.
                let idle = LiverySessionEngine::new(OrtetFetcher::local_only());
                let page = Self::page(&idle, app.logical_size(), "about:blank")?;
                let outcome = app.session_driver().install(page, "about:blank".into());
                app.present_driver_outcome(&outcome);
                Response::DeleteSession
            },
            Cmd::GetWindowHandles => value(json!(self.handles())),
            Cmd::SwitchToWindow(p) => {
                self.switch(app, &p.handle)?;
                Response::Void
            },
            Cmd::GetTimeouts => value(self.timeouts()),
            Cmd::SetTimeouts(t) => {
                if let Some(ms) = t.script {
                    self.script_ms = ms;
                }
                if let Some(Some(ms)) = t.page_load {
                    self.page_ms = ms;
                }
                if let Some(Some(ms)) = t.implicit {
                    self.implicit_ms = ms;
                }
                Response::Void
            },
            _ if !self.selected => return Err(error(Code::NoSuchWindow, "selected window closed")),
            Cmd::GetWindowHandle => value(json!(self.active)),
            Cmd::NewWindow(_) => {
                // The requested type is a hint. Ortet supports real tab contexts.
                let handle = id();
                let wake = ScriptWake::new();
                let proxy = events.create_proxy();
                wake.set_callback(move |_| proxy.wake_up());
                let engine = make_engine_with_wake(
                    app.config.engine,
                    self.fetcher.clone(),
                    wake.clone(),
                    Some(app.presenter.graphics(app.config.canvas_gpu)),
                    app.config.rtc_bind,
                    app.window_metrics.clone(),
                )
                .map_err(|e| error(Code::UnknownError, e))?;
                let mut session = Self::page(engine.as_ref(), app.logical_size(), "about:blank")?;
                session.set_hidden(true);
                self.parked.insert(
                    handle.clone(),
                    ParkedPage {
                        engine,
                        wake,
                        session,
                        address: "about:blank".into(),
                        input: Default::default(),
                        cursor: (0.0, 0.0),
                        modifiers: Default::default(),
                    },
                );
                Response::NewWindow(NewWindowResponse {
                    handle,
                    typ: "tab".into(),
                })
            },
            Cmd::CloseWindow => {
                let old = self.active.clone();
                if let Some(next) = self.parked.keys().next().cloned() {
                    self.switch(app, &next)?;
                    self.parked.remove(&old);
                    self.selected = false;
                    Response::CloseWindow(CloseWindowResponse(self.handles()))
                } else {
                    self.selected = false;
                    Response::CloseWindow(CloseWindowResponse(vec![]))
                }
            },
            Cmd::Get(p) => {
                let url = url::Url::parse(&p.url)
                    .map_err(|e| error(Code::InvalidArgument, e.to_string()))?;
                let started = Instant::now();
                let page = Self::page(app.engine.as_ref(), app.logical_size(), url.as_str())?;
                let outcome = app.session_driver().install(page, p.url);
                app.present_driver_outcome(&outcome);
                if started.elapsed() >= std::time::Duration::from_millis(self.page_ms) {
                    return Err(error(Code::Timeout, "page load deadline elapsed"));
                }
                Response::Void
            },
            Cmd::GetCurrentUrl => value(json!(app.address)),
            Cmd::GetTitle => value(self.script(app, "return document.title", vec![])?),
            Cmd::GetPageSource => {
                value(self.script(app, "return document.documentElement.outerHTML", vec![])?)
            },
            Cmd::GetWindowRect => Response::WindowRect(Self::rect(app)?),
            Cmd::SetWindowRect(p) => {
                let win = app
                    .window
                    .as_ref()
                    .ok_or_else(|| error(Code::NoSuchWindow, "window closed"))?;
                let cur = Self::rect(app)?;
                if p.x.is_some() && p.y.is_some() {
                    win.set_outer_position(
                        winit::dpi::LogicalPosition::new(
                            p.x.unwrap_or(cur.x),
                            p.y.unwrap_or(cur.y),
                        )
                        .into(),
                    );
                }
                if p.width.is_some() && p.height.is_some() {
                    let inner = win.surface_size().to_logical::<i32>(win.scale_factor());
                    let w = (p.width.unwrap_or(cur.width) - cur.width + inner.width).max(1) as u32;
                    let h =
                        (p.height.unwrap_or(cur.height) - cur.height + inner.height).max(1) as u32;
                    let logical = winit::dpi::LogicalSize::new(w, h);
                    let previous = win.surface_size();
                    let requested = logical.to_physical(win.scale_factor());
                    if let Some(applied) = win.request_surface_size(logical.into()) {
                        // Synchronous platforms can omit SurfaceResized entirely.
                        app.resize_surface(applied);
                        app.render(events);
                    } else {
                        self.resize = Some(Resize {
                            reply: reply.clone(),
                            previous,
                            requested,
                            deadline: Instant::now() + std::time::Duration::from_secs(1),
                        });
                        return Ok(None);
                    }
                }
                Response::WindowRect(Self::rect(app)?)
            },
            Cmd::ExecuteScript(p) | Cmd::ExecuteAsyncScript(p) => {
                self.start_script(app, &p.script, p.args.unwrap_or_default(), asynchronous)?;
                if let Some(v) = self.read_result(app)? {
                    value(v)
                } else {
                    self.pending = Some(Pending {
                        reply: reply.clone(),
                        deadline: self.script_ms.and_then(|ms| {
                            Instant::now().checked_add(std::time::Duration::from_millis(ms))
                        }),
                    });
                    app.request_redraw();
                    return Ok(None);
                }
            },
            Cmd::FindElement(p) | Cmd::FindElements(p) => {
                let query = match p.using {
                    LocatorStrategy::CSSSelector => "querySelectorAll",
                    LocatorStrategy::TagName => "getElementsByTagName",
                    _ => {
                        return Err(error(
                            Code::UnsupportedOperation,
                            "locator strategy unavailable",
                        ));
                    },
                };
                let lookup = Lookup {
                    reply: reply.clone(),
                    method: query,
                    selector: p.value,
                    single,
                    deadline: Instant::now()
                        .checked_add(std::time::Duration::from_millis(self.implicit_ms))
                        .ok_or_else(|| {
                            error(Code::InvalidArgument, "implicit timeout out of range")
                        })?,
                };
                if let Some(result) = self.locate(app, &lookup)? {
                    result
                } else {
                    self.lookup = Some(lookup);
                    return Ok(None);
                }
            },
            Cmd::ElementClick(el) => {
                self.click(app, &el)?;
                Response::Void
            },
            Cmd::PerformActions(actions) => {
                self.start_actions(actions, reply.clone())?;
                self.run_actions(app);
                return Ok(None);
            },
            Cmd::ReleaseActions => {
                self.release(app);
                Response::Void
            },
            Cmd::SwitchToFrame(p) if matches!(p.id, FrameId::Top) => Response::Void,
            Cmd::SwitchToParentFrame => Response::Void,
            Cmd::TakeScreenshot => {
                app.webdriver_capture = Some(Capture::Requested);
                app.render(events);
                let frame = match app.webdriver_capture.take() {
                    Some(Capture::Ready(result)) => {
                        result.map_err(|e| error(Code::UnableToCaptureScreen, e))?
                    },
                    _ => {
                        return Err(error(
                            Code::UnableToCaptureScreen,
                            "current frame did not reach the window",
                        ));
                    },
                };
                let mut png = Vec::new();
                {
                    let mut enc = png::Encoder::new(&mut png, frame.width, frame.height);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    enc.write_header()
                        .and_then(|mut w| w.write_image_data(&frame.rgba))
                        .map_err(|e| error(Code::UnableToCaptureScreen, e.to_string()))?;
                }
                value(json!(base64::engine::general_purpose::STANDARD.encode(png)))
            },
            _ => {
                return Err(error(
                    Code::UnsupportedOperation,
                    "command is not implemented by Ortet",
                ));
            },
        };
        Ok(Some(res))
    }
    fn timeouts(&self) -> Value {
        json!({"script":self.script_ms,"pageLoad":self.page_ms,"implicit":self.implicit_ms})
    }
}
