// SPDX-License-Identifier: MPL-2.0
use super::*;
use ::webdriver::command::ActionsParameters;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct InputState {
    buttons: Vec<SessionPointerButton>,
    keys: Vec<String>,
    schedule: VecDeque<(Instant, Value)>,
    pub(super) reply: Option<Reply>,
}
impl Driver {
    fn center(&self, app: &mut Ortet, el: &WebElement) -> ResultOf<(f32, f32)> {
        let point=self.script(app, "const r=arguments[0].getBoundingClientRect(); const x0=Math.max(0,r.x),y0=Math.max(0,r.y); const x1=Math.min(innerWidth,r.x+r.width),y1=Math.min(innerHeight,r.y+r.height); return x1<x0 || y1<y0 ? null : [(x0+x1)/2,(y0+y1)/2];",vec![json!(el)])?;
        Ok((
            point[0]
                .as_f64()
                .ok_or_else(|| error(Code::ElementNotInteractable, "element outside viewport"))?
                as f32,
            point[1]
                .as_f64()
                .ok_or_else(|| error(Code::ElementNotInteractable, "element outside viewport"))?
                as f32,
        ))
    }
    pub(super) fn click(&self, app: &mut Ortet, el: &WebElement) -> ResultOf<()> {
        let (x, y) = self.center(app, el)?;
        app.cursor = (x, y);
        let outcome = app.session_driver().click(x, y);
        app.present_driver_outcome(&outcome);
        Ok(())
    }
    pub(super) fn start_actions(
        &mut self,
        actions: ActionsParameters,
        reply: Reply,
    ) -> ResultOf<()> {
        // Webdriver has already validated and deserialized the entire sequence.
        // Transpose per-device sequences into the standard synchronized ticks.
        let sources = serde_json::to_value(actions.actions)
            .map_err(|e| error(Code::InvalidArgument, e.to_string()))?;
        let sources = sources
            .as_array()
            .ok_or_else(|| error(Code::InvalidArgument, "expected sources"))?;
        let mut ids = std::collections::HashSet::new();
        for s in sources {
            if !ids.insert(&s["id"]) {
                return Err(error(Code::InvalidArgument, "duplicate input source"));
            }
            if s["type"] == "pointer"
                && s["parameters"]["pointerType"]
                    .as_str()
                    .is_some_and(|k| k != "mouse")
            {
                return Err(error(
                    Code::UnsupportedOperation,
                    "only mouse pointer input is available",
                ));
            }
        }
        let count = sources
            .iter()
            .filter_map(|s| s["actions"].as_array().map(Vec::len))
            .max()
            .unwrap_or(0);
        let mut at = Instant::now();
        let mut queue = VecDeque::new();
        for i in 0..count {
            let mut duration = 0;
            for action in sources.iter().filter_map(|s| s["actions"].get(i)) {
                duration = duration.max(action["duration"].as_u64().unwrap_or(0));
                if action["type"] != "pause" {
                    queue.push_back((at, action.clone()));
                }
            }
            at = at
                .checked_add(std::time::Duration::from_millis(duration))
                .ok_or_else(|| error(Code::InvalidArgument, "action duration out of range"))?;
        }
        queue.push_back((at, Value::Null));
        self.input.schedule = queue;
        self.input.reply = Some(reply);
        Ok(())
    }
    pub(super) fn run_actions(&mut self, app: &mut Ortet) {
        while self
            .input
            .schedule
            .front()
            .is_some_and(|(at, _)| *at <= Instant::now())
        {
            let Some((_, a)) = self.input.schedule.pop_front() else {
                break;
            };
            let result = if a.is_null() {
                Ok(())
            } else {
                self.action(app, &a)
            };
            if a.is_null() || result.is_err() {
                self.input.schedule.clear();
                if let Some(reply) = self.input.reply.take() {
                    let _ = reply.send(result.map(|_| Response::Void));
                }
                return;
            }
        }
    }
    fn action(&mut self, app: &mut Ortet, a: &Value) -> ResultOf<()> {
        match a["type"].as_str() {
            Some("pointerMove" | "scroll") => {
                let (ox, oy) = match a["origin"].as_str() {
                    None if a["origin"].is_object() => {
                        let el: WebElement = serde_json::from_value(a["origin"].clone())
                            .map_err(|e| error(Code::InvalidArgument, e.to_string()))?;
                        self.center(app, &el)?
                    },
                    Some("pointer") => app.cursor,
                    _ => (0., 0.),
                };
                let x = ox + a["x"].as_f64().unwrap_or(0.) as f32;
                let y = oy + a["y"].as_f64().unwrap_or(0.) as f32;
                let (w, h) = app.logical_size();
                if x < 0. || y < 0. || x >= w as f32 || y >= h as f32 {
                    return Err(error(Code::MoveTargetOutOfBounds, "point outside viewport"));
                }
                if a["type"] == "scroll" {
                    app.session.scroll_at(
                        x,
                        y,
                        a["deltaX"].as_f64().unwrap_or(0.) as f32,
                        a["deltaY"].as_f64().unwrap_or(0.) as f32,
                    );
                } else {
                    app.cursor = (x, y);
                    app.apply_input(SessionInput::PointerMoved {
                        x,
                        y,
                        modifiers: app.modifiers,
                    });
                }
            },
            Some("pointerDown" | "pointerUp") => {
                let button = match a["button"].as_u64() {
                    Some(0) => SessionPointerButton::Primary,
                    Some(1) => SessionPointerButton::Auxiliary,
                    Some(2) => SessionPointerButton::Secondary,
                    _ => {
                        return Err(error(
                            Code::UnsupportedOperation,
                            "unsupported pointer button",
                        ));
                    },
                };
                let down = a["type"] == "pointerDown";
                if down && !self.input.buttons.contains(&button) {
                    self.input.buttons.push(button);
                }
                if !down {
                    self.input.buttons.retain(|b| *b != button);
                }
                let (x, y) = app.cursor;
                app.apply_input(SessionInput::PointerButton {
                    x,
                    y,
                    button,
                    state: button_state(down),
                    modifiers: app.modifiers,
                });
            },
            Some("keyDown" | "keyUp") => {
                let text = a["value"]
                    .as_str()
                    .ok_or_else(|| error(Code::InvalidArgument, "missing key"))?;
                let down = a["type"] == "keyDown";
                let repeat = down && self.input.keys.iter().any(|k| k == text);
                if down && !repeat {
                    self.input.keys.push(text.into());
                }
                if !down {
                    self.input.keys.retain(|k| k != text);
                }
                let key = match text {
                    "\u{e003}" => SessionKey::Backspace,
                    "\u{e004}" => SessionKey::Tab,
                    "\u{e006}" | "\u{e007}" => SessionKey::Enter,
                    "\u{e008}" => {
                        app.modifiers.shift = down;
                        SessionKey::Unidentified
                    },
                    "\u{e009}" => {
                        app.modifiers.control = down;
                        SessionKey::Unidentified
                    },
                    "\u{e00a}" => {
                        app.modifiers.alt = down;
                        SessionKey::Unidentified
                    },
                    "\u{e03d}" => {
                        app.modifiers.meta = down;
                        SessionKey::Unidentified
                    },
                    "\u{e00c}" => SessionKey::Escape,
                    "\u{e00d}" => SessionKey::Space,
                    "\u{e012}" => SessionKey::ArrowLeft,
                    "\u{e013}" => SessionKey::ArrowUp,
                    "\u{e014}" => SessionKey::ArrowRight,
                    "\u{e015}" => SessionKey::ArrowDown,
                    "\u{e017}" => SessionKey::Delete,
                    key if key.chars().any(|c| ('\u{e000}'..='\u{e05d}').contains(&c)) => {
                        return Err(error(
                            Code::UnsupportedOperation,
                            "unsupported WebDriver key",
                        ));
                    },
                    key => SessionKey::Character(key.into()),
                };
                let printable = matches!(key, SessionKey::Character(_) | SessionKey::Space);
                app.apply_input(SessionInput::Key {
                    key,
                    state: button_state(down),
                    modifiers: app.modifiers,
                    repeat,
                });
                if down && printable && !app.modifiers.control && !app.modifiers.meta {
                    app.apply_input(SessionInput::KeyboardText(if text == "\u{e00d}" {
                        " ".into()
                    } else {
                        text.into()
                    }));
                }
            },
            _ => {
                return Err(error(
                    Code::UnsupportedOperation,
                    "unsupported input action",
                ));
            },
        }
        app.request_redraw();
        Ok(())
    }
    pub(super) fn release(&mut self, app: &mut Ortet) {
        for key in self.input.keys.clone().into_iter().rev() {
            let _ = self.action(app, &json!({"type":"keyUp","value":key}));
        }
        for b in std::mem::take(&mut self.input.buttons).into_iter().rev() {
            let (x, y) = app.cursor;
            app.apply_input(SessionInput::PointerButton {
                x,
                y,
                button: b,
                state: SessionButtonState::Released,
                modifiers: app.modifiers,
            });
        }
    }
}
fn button_state(down: bool) -> SessionButtonState {
    if down {
        SessionButtonState::Pressed
    } else {
        SessionButtonState::Released
    }
}
