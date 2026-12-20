use std::cell::RefCell;
use std::rc::Rc;

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::{HostState, Runtime};

#[derive(Debug)]
pub struct WebRtcError {
    pub name: &'static str,
    pub message: String,
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WebRtcOperation {
    CreateOffer,
    CreateAnswer,
    SetLocalDescription,
    SetRemoteDescription,
    AddIceCandidate,
    RestartIce,
    GetConfiguration,
    SetConfiguration,
    CreateDataChannel,
    Send,
    CloseDataChannel,
    BufferedAmountLowThreshold,
    GetStats,
    Snapshot,
    Close,
}

pub trait WebRtcPeer {
    fn call(&self, operation: WebRtcOperation, payload: &str) -> Result<String, WebRtcError>;
    fn poll(&self, budget: usize) -> Vec<String>;
    fn wake_delay(&self) -> std::time::Duration;
}

pub trait WebRtcFactory {
    fn create(&self, configuration: &str) -> Result<Rc<dyn WebRtcPeer>, WebRtcError>;
}

fn arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>, index: usize) -> Result<String, E::Error> {
    let value = cx.arg(index);
    cx.value_to_string(&value)
}

fn envelope(result: Result<String, WebRtcError>) -> String {
    match result {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value) => serde_json::json!({"ok":true,"result":value}).to_string(),
            Err(_) => serde_json::json!({"ok":false,"name":"OperationError","message":"Invalid RTC host reply"}).to_string(),
        },
        Err(error) => serde_json::json!({"ok":false,"name":error.name,"message":error.message}).to_string(),
    }
}

fn active_document(host: &RefCell<HostState>, realm: script_engine_api::RealmId) -> bool {
    host.borrow()
        .agent
        .upgrade()
        .is_some_and(|agent| agent.borrow().hosts.contains_key(&realm))
}

fn discarded() -> WebRtcError {
    WebRtcError {
        name: "InvalidStateError",
        message: "RTC document was discarded".into(),
    }
}

struct Create;
impl<E: ScriptEngine> NativeFn<E> for Create {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let configuration = arg::<E>(cx, 0)?;
        let data = cx
            .host_data()
            .ok_or_else(|| cx.error("missing RTC document"))?;
        let host = data
            .downcast_ref::<RefCell<HostState>>()
            .ok_or_else(|| cx.error("invalid RTC document"))?;
        if !active_document(host, cx.current_realm()) {
            return cx.make_string(&envelope(Err(discarded())));
        }
        let factory = host.borrow().webrtc_factory.clone();
        let result = match factory {
            Some(factory) => factory.create(&configuration).and_then(|peer| {
                let mut host = host.borrow_mut();
                let id = host
                    .webrtc_next_id
                    .checked_add(1)
                    .ok_or_else(|| WebRtcError {
                        name: "QuotaExceededError",
                        message: "RTC handle space exhausted".into(),
                    })?;
                host.webrtc_next_id = id;
                host.webrtc_peers.insert(id, peer);
                Ok(serde_json::json!({"id":id.to_string()}).to_string())
            }),
            None => Err(WebRtcError {
                name: "NotSupportedError",
                message: "No WebRTC host is installed".into(),
            }),
        };
        cx.make_string(&envelope(result))
    }
}

struct Command;
impl<E: ScriptEngine> NativeFn<E> for Command {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = arg::<E>(cx, 0)?.parse::<u64>().ok();
        let operation = arg::<E>(cx, 1)?;
        let payload = arg::<E>(cx, 2)?;
        let data = cx
            .host_data()
            .ok_or_else(|| cx.error("missing RTC document"))?;
        let host = data
            .downcast_ref::<RefCell<HostState>>()
            .ok_or_else(|| cx.error("invalid RTC document"))?;
        if !active_document(host, cx.current_realm()) {
            return cx.make_string(&envelope(Err(discarded())));
        }
        let peer = id.and_then(|id| host.borrow().webrtc_peers.get(&id).cloned());
        let operation =
            serde_json::from_value::<WebRtcOperation>(serde_json::Value::String(operation));
        let result = match (peer, operation) {
            (Some(peer), Ok(operation)) => {
                let result = peer.call(operation, &payload);
                if matches!(operation, WebRtcOperation::Close) {
                    if let Some(id) = id {
                        host.borrow_mut().webrtc_peers.remove(&id);
                    }
                }
                result
            },
            _ => Err(WebRtcError {
                name: "InvalidStateError",
                message: "RTC peer is unavailable".into(),
            }),
        };
        cx.make_string(&envelope(result))
    }
}

pub(crate) fn install<E: ScriptEngine>(
    surface: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    surface.set_function::<Create>("__rtc_new", 1)?;
    surface.set_function::<Command>("__rtc_command", 3)?;
    surface.eval(include_str!("webrtc/bootstrap.js"))?;
    Ok(())
}

pub(crate) fn revoke(host: &crate::SharedHost) {
    let mut host = host.borrow_mut();
    host.webrtc_peers.clear();
    host.webrtc_factory = None;
}

pub(crate) fn discard_from_call<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
    agent: &Rc<RefCell<crate::AgentState>>,
    realm: script_engine_api::RealmId,
) {
    let hook = agent
        .borrow()
        .task_hooks
        .get(&(realm, "__rtcDiscard"))
        .cloned();
    if let Some(function) = hook.as_ref().and_then(|v| v.downcast_ref::<E::Value>()) {
        let _ = E::call_from_call(cx, function, function, &[]);
    }
}

impl<E: ScriptEngine> Runtime<E> {
    pub fn set_webrtc_factory(&mut self, factory: Rc<dyn WebRtcFactory>) {
        self.host().borrow_mut().webrtc_factory = Some(factory);
    }

    pub fn pump_webrtc(&mut self, budget: usize) -> usize {
        let peers: Vec<_> = self
            .agent
            .borrow()
            .hosts
            .iter()
            .flat_map(|(&realm, host)| {
                host.borrow()
                    .webrtc_peers
                    .iter()
                    .map(|(&id, peer)| (realm, id, peer.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        if peers.is_empty() {
            return 0;
        }
        let cursor = self.host.borrow().webrtc_poll_cursor % peers.len();
        let mut delivered = 0;
        for turn in 0..budget {
            let (realm, id, peer) = &peers[(cursor + turn) % peers.len()];
            let active = self
                .agent
                .borrow()
                .hosts
                .get(realm)
                .is_some_and(|host| host.borrow().webrtc_peers.contains_key(id));
            if !active {
                continue;
            }
            for observation in peer.poll(1) {
                if let Err(error) =
                    self.call_event_task(*realm, "__rtcDeliver", &[&id.to_string(), &observation])
                {
                    self.report_script_exception(&format!("RTC event delivery: {error}"), None);
                }
                self.run_microtasks();
                delivered += 1;
            }
        }
        self.host.borrow_mut().webrtc_poll_cursor = (cursor + budget) % peers.len();
        delivered
    }

    pub fn pending_webrtc(&self) -> usize {
        self.agent
            .borrow()
            .hosts
            .values()
            .map(|host| host.borrow().webrtc_peers.len())
            .sum()
    }

    pub fn next_webrtc_delay(&self) -> Option<f64> {
        self.agent
            .borrow()
            .hosts
            .values()
            .flat_map(|host| {
                host.borrow()
                    .webrtc_peers
                    .values()
                    .map(|peer| peer.wake_delay())
                    .collect::<Vec<_>>()
            })
            .min()
            .map(|delay| delay.as_secs_f64() * 1000.0)
    }
}
