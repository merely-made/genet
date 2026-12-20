use std::cell::RefCell;

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::{HostState, Runtime};

#[derive(Clone, Debug)]
pub struct WebSocketRequest {
    pub url: String,
    pub protocols: Vec<String>,
    pub origin: String,
}

pub trait WebSocketHandler {
    fn connect(&self, id: u64, request: WebSocketRequest);
    fn send_text(&self, id: u64, text: String);
    fn send_binary(&self, id: u64, data: Vec<u8>);
    fn close(&self, id: u64, code: Option<u16>, reason: String);
}

fn host_handler<E: ScriptEngine>(
    cx: &mut E::CallCx<'_>,
) -> Option<std::rc::Rc<dyn WebSocketHandler>> {
    let data = cx.host_data()?;
    let cell = data.downcast_ref::<RefCell<HostState>>()?;
    let h = cell.borrow().websocket.clone();
    h
}

fn arg_string<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<String, E::Error> {
    let a = cx.arg(i);
    cx.value_to_string(&a)
}

fn arg_u64<E: ScriptEngine>(cx: &mut E::CallCx<'_>, i: usize) -> Result<u64, E::Error> {
    Ok(arg_string::<E>(cx, i)?.parse::<u64>().unwrap_or(0))
}

fn binary_string_to_bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u8).collect()
}

pub(crate) struct WsConnect;

impl<E: ScriptEngine> NativeFn<E> for WsConnect {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = arg_u64::<E>(cx, 0)?;
        let url = arg_string::<E>(cx, 1)?;
        let flat = arg_string::<E>(cx, 2)?;
        let origin = arg_string::<E>(cx, 3)?;
        let protocols: Vec<String> = if flat.is_empty() {
            Vec::new()
        } else {
            flat.split('\n').map(str::to_owned).collect()
        };
        match host_handler::<E>(cx) {
            Some(handler) => {
                handler.connect(
                    id,
                    WebSocketRequest {
                        url,
                        protocols,
                        origin,
                    },
                );
                cx.make_string("")
            },
            None => cx.make_string("no-handler"),
        }
    }
}

pub(crate) struct WsSendText;

impl<E: ScriptEngine> NativeFn<E> for WsSendText {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = arg_u64::<E>(cx, 0)?;
        let text = arg_string::<E>(cx, 1)?;
        if let Some(handler) = host_handler::<E>(cx) {
            handler.send_text(id, text);
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct WsSendBinary;

impl<E: ScriptEngine> NativeFn<E> for WsSendBinary {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = arg_u64::<E>(cx, 0)?;
        let data = binary_string_to_bytes(&arg_string::<E>(cx, 1)?);
        if let Some(handler) = host_handler::<E>(cx) {
            handler.send_binary(id, data);
        }
        Ok(cx.undefined())
    }
}

pub(crate) struct WsClose;

impl<E: ScriptEngine> NativeFn<E> for WsClose {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let id = arg_u64::<E>(cx, 0)?;
        let code_str = arg_string::<E>(cx, 1)?;
        let reason = arg_string::<E>(cx, 2)?;
        let code = code_str.parse::<u16>().ok();
        if let Some(handler) = host_handler::<E>(cx) {
            handler.close(id, code, reason);
        }
        Ok(cx.undefined())
    }
}

pub(crate) fn install_websocket_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<WsConnect>("__websocket_connect", 4)?;
    engine.set_function::<WsSendText>("__websocket_send_text", 2)?;
    engine.set_function::<WsSendBinary>("__websocket_send_binary", 2)?;
    engine.set_function::<WsClose>("__websocket_close", 3)?;
    engine.eval(WEBSOCKET_BOOTSTRAP)?;
    Ok(())
}

impl<E: ScriptEngine> Runtime<E> {
    fn deliver_websocket_task(&mut self, name: &'static str, args: &[&str]) {
        if let Err(error) = self.call_event_task(self.top_realm(), name, args) {
            self.report_script_exception(&format!("WebSocket delivery: {error}"), None);
        }
        self.run_microtasks();
    }

    pub fn set_websocket_handler(&mut self, handler: Box<dyn WebSocketHandler>) {
        self.host().borrow_mut().websocket = Some(std::rc::Rc::from(handler));
    }

    pub fn ws_open(&mut self, id: u64, protocol: &str, extensions: &str) {
        self.deliver_websocket_task("__websocketOpen", &[&id.to_string(), protocol, extensions]);
    }

    pub fn ws_message_text(&mut self, id: u64, text: &str) {
        self.deliver_websocket_task("__websocketMessageText", &[&id.to_string(), text]);
    }

    pub fn ws_message_binary(&mut self, id: u64, bytes: &[u8]) {
        let binary = bytes.iter().map(|&byte| char::from(byte)).collect::<String>();
        self.deliver_websocket_task("__websocketMessageBinary", &[&id.to_string(), &binary]);
    }

    pub fn ws_flushed(&mut self, id: u64, n: u64) {
        self.deliver_websocket_task("__websocketFlushed", &[&id.to_string(), &n.to_string()]);
    }

    pub fn ws_error(&mut self, id: u64) {
        self.deliver_websocket_task("__websocketError", &[&id.to_string()]);
    }

    pub fn ws_close(&mut self, id: u64, code: u16, reason: &str, was_clean: bool) {
        self.deliver_websocket_task(
            "__websocketClose",
            &[&id.to_string(), &code.to_string(), reason, if was_clean { "true" } else { "false" }],
        );
    }

    pub fn pending_websockets(&mut self) -> usize {
        let pending = self.call_task(self.top_realm(), "__websocketPending", &[])
            .and_then(|value| self.engine.value_to_string(&value)
                .map_err(|error| script_engine_api::RealmError::Engine(self.engine.describe_error(&error))))
            .and_then(|text| text.parse()
                .map_err(|_| script_engine_api::RealmError::Refused("private websocket pending hook returned an invalid count")));
        match pending {
            Ok(count) => count,
            Err(error) => {
                self.report_script_exception(&format!("WebSocket pending count: {error}"), None);
                1
            }
        }
    }

    pub fn fail_all_websockets(&mut self) {
        self.deliver_websocket_task("__websocketFailAll", &[]);
    }
}

const WEBSOCKET_BOOTSTRAP: &str = r#"
(function() {
  var FormOps = globalThis.__formsPrivate;
  var CONNECTING = 0, OPEN = 1, CLOSING = 2, CLOSED = 3;
  var sockets = Object.create(null);
  var nextId = 1;

  function syntaxError(message) {
    return new DOMException(message, 'SyntaxError');
  }

  function utf8Len(s) {
    var n = 0;
    for (var i = 0; i < s.length; i++) {
      var c = s.charCodeAt(i);
      if (c < 0x80) n += 1;
      else if (c < 0x800) n += 2;
      else if (c >= 0xD800 && c <= 0xDBFF && i + 1 < s.length &&
               s.charCodeAt(i + 1) >= 0xDC00 && s.charCodeAt(i + 1) <= 0xDFFF) { n += 4; i++; }
      else n += 3;
    }
    return n;
  }
  function utf8Bytes(s) {
    var out = [];
    for (var i = 0; i < s.length; i++) {
      var c = s.charCodeAt(i);
      if (c >= 0xD800 && c <= 0xDBFF) {
        var d = i + 1 < s.length ? s.charCodeAt(i + 1) : 0;
        if (d >= 0xDC00 && d <= 0xDFFF) { c = 0x10000 + ((c - 0xD800) << 10) + (d - 0xDC00); i++; }
        else c = 0xFFFD;
      } else if (c >= 0xDC00 && c <= 0xDFFF) c = 0xFFFD;
      if (c < 0x80) out.push(c);
      else if (c < 0x800) out.push(0xC0 | (c >> 6), 0x80 | (c & 63));
      else if (c < 0x10000) out.push(0xE0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
      else out.push(0xF0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    }
    return out;
  }
  function bytesToBinaryString(bytes) { return FormOps.binary(bytes); }

  function defineHandler(proto, type) {
    var slot = '_on' + type;
    Object.defineProperty(proto, 'on' + type, {
      configurable: true,
      enumerable: true,
      get: function() { return this[slot] || null; },
      set: function(fn) {
        if (this[slot]) this.removeEventListener(type, this[slot]);
        this[slot] = (typeof fn === 'function') ? fn : null;
        if (this[slot]) this.addEventListener(type, this[slot]);
      }
    });
  }
  function readOnly(proto, name, get) {
    Object.defineProperty(proto, name, { configurable: true, enumerable: true, get: get });
  }
  function defineGlobal(name, ctor, length) {
    Object.defineProperty(ctor, 'length', { value: length, writable: false, configurable: true });
    Object.defineProperty(ctor, 'name', { value: name, writable: false, configurable: true });
    Object.defineProperty(ctor, 'prototype', { writable: false });
    if (typeof Symbol !== 'undefined' && Symbol.toStringTag) {
      ctor.prototype[Symbol.toStringTag] = name;
    }
    Object.defineProperty(globalThis, name, {
      value: ctor, writable: true, enumerable: false, configurable: true
    });
  }

  function CloseEvent(type, init) {
    if (arguments.length < 1) throw new TypeError('CloseEvent requires a type');
    Event.call(this, type, init);
    init = init || {};
    this.wasClean = !!init.wasClean;
    this.code = init.code === undefined ? 0 : (Number(init.code) >>> 0) & 0xFFFF;
    this.reason = init.reason === undefined ? '' : String(init.reason);
  }
  CloseEvent.prototype = Object.create(Event.prototype);
  CloseEvent.prototype.constructor = CloseEvent;
  defineGlobal('CloseEvent', CloseEvent, 1);

  var TOKEN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;

  function parseWsUrl(input) {
    var resolved = __resolve_url(String(input));
    var json = __url_parse(resolved, '');
    if (!json) throw syntaxError('Invalid WebSocket URL');
    var u = JSON.parse(json);
    var scheme = u.protocol;
    if (scheme === 'http:' || scheme === 'ws:') scheme = 'ws';
    else if (scheme === 'https:' || scheme === 'wss:') scheme = 'wss';
    else throw syntaxError('The URL\'s scheme must be either ws or wss');
    if (u.hash !== '' || u.href.indexOf('#') >= 0) throw syntaxError('The URL contains a fragment identifier');
    if (u.protocol !== scheme + ':') {
      var re = __url_with(u.href, 'protocol', scheme);
      if (!re) throw syntaxError('Invalid WebSocket URL');
      u = JSON.parse(re);
    }
    return u;
  }

  function normalizeProtocols(protocols) {
    var list;
    if (protocols === undefined) list = [];
    else if (typeof protocols === 'string') list = [protocols];
    else if (protocols === null) list = ['null'];
    else if (typeof protocols === 'object' && typeof protocols.length === 'number') {
      list = [];
      for (var i = 0; i < protocols.length; i++) list.push(String(protocols[i]));
    } else list = [String(protocols)];
    var seen = Object.create(null);
    for (var j = 0; j < list.length; j++) {
      var p = list[j];
      if (!TOKEN.test(p)) throw syntaxError('The subprotocol \'' + p + '\' is invalid');
      var key = p.toLowerCase();
      if (seen[key]) throw syntaxError('The subprotocol \'' + p + '\' is duplicated');
      seen[key] = true;
    }
    return list;
  }

  function WebSocket(url, protocols) {
    if (!(this instanceof WebSocket)) throw new TypeError("Constructor WebSocket requires 'new'");
    if (arguments.length < 1) throw new TypeError('WebSocket requires a url');
    EventTarget.call(this);
    var parsed = parseWsUrl(url);
    var list = normalizeProtocols(protocols);

    this._id = nextId++;
    this._url = parsed.href;
    this._origin = parsed.origin;
    this._readyState = CONNECTING;
    this._buffered = 0;
    this._protocol = '';
    this._extensions = '';
    this._binaryType = 'blob';
    sockets[this._id] = this;

    var pageOrigin = '';
    try { pageOrigin = (typeof location !== 'undefined' && location.origin) ? location.origin : ''; }
    catch (e) { pageOrigin = ''; }
    var answer = __websocket_connect(String(this._id), this._url, list.join('\n'), pageOrigin);
    if (answer === 'no-handler') {
      var self = this;
      setTimeout(function() { fail(self); }, 0);
    }
  }
  WebSocket.prototype = Object.create(EventTarget.prototype);
  WebSocket.prototype.constructor = WebSocket;

  readOnly(WebSocket.prototype, 'url', function() { return this._url; });
  readOnly(WebSocket.prototype, 'readyState', function() { return this._readyState; });
  readOnly(WebSocket.prototype, 'bufferedAmount', function() { return this._buffered; });
  readOnly(WebSocket.prototype, 'protocol', function() { return this._protocol; });
  readOnly(WebSocket.prototype, 'extensions', function() { return this._extensions; });
  Object.defineProperty(WebSocket.prototype, 'binaryType', {
    configurable: true, enumerable: true,
    get: function() { return this._binaryType; },
    set: function(v) { v = String(v); if (v === 'blob' || v === 'arraybuffer') this._binaryType = v; }
  });
  ['open', 'message', 'error', 'close'].forEach(function(t) { defineHandler(WebSocket.prototype, t); });

  var CONSTANTS = { CONNECTING: CONNECTING, OPEN: OPEN, CLOSING: CLOSING, CLOSED: CLOSED };
  Object.keys(CONSTANTS).forEach(function(name) {
    var d = { value: CONSTANTS[name], writable: false, enumerable: true, configurable: false };
    Object.defineProperty(WebSocket, name, d);
    Object.defineProperty(WebSocket.prototype, name, d);
  });

  WebSocket.prototype.send = function(data) {
    if (arguments.length < 1) throw new TypeError('send requires an argument');
    if (this._readyState === CONNECTING) {
      throw new DOMException('Still in CONNECTING state.', 'InvalidStateError');
    }
    var bytes = null, text = null, len = 0;
    if (FormOps.isBlob(data)) {
      bytes = FormOps.blob(data).bytes; len = bytes.length;
    } else if (data instanceof ArrayBuffer) {
      bytes = new Uint8Array(data.slice(0)); len = bytes.length;
    } else if (ArrayBuffer.isView(data)) {
      bytes = new Uint8Array(data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength));
      len = bytes.length;
    } else {
      text = String(data); len = utf8Len(text);
    }
    if (this._readyState !== OPEN) { this._buffered += len; return; }
    this._buffered += len;
    if (text !== null) __websocket_send_text(String(this._id), text);
    else __websocket_send_binary(String(this._id), bytesToBinaryString(bytes));
  };

  WebSocket.prototype.close = function(code, reason) {
    var wire = '';
    if (code !== undefined) {
      var c = Number(code);
      if (isNaN(c)) c = 0;
      c = Math.round(c);
      if (c < 0) c = 0;
      if (c > 65535) c = 65535;
      if (!(c === 1000 || (c >= 3000 && c <= 4999))) {
        throw new DOMException('The close code must be 1000 or in 3000-4999.', 'InvalidAccessError');
      }
      wire = String(c);
    }
    var r = (reason === undefined || reason === null) ? '' : String(reason);
    if (utf8Len(r) > 123) {
      throw syntaxError('The close reason must not be longer than 123 UTF-8 bytes.');
    }
    if (this._readyState === CLOSING || this._readyState === CLOSED) return;
    this._readyState = CLOSING;
    __websocket_close(String(this._id), wire, r);
  };

  function live(id) {
    var ws = sockets[id];
    return (ws && ws._readyState !== CLOSED) ? ws : null;
  }
  function finish(ws, code, reason, clean) {
    ws._readyState = CLOSED;
    delete sockets[ws._id];
    var e = new CloseEvent('close', { wasClean: clean, code: code, reason: reason });
    ws.dispatchEvent(e);
  }
  function fail(ws) {
    if (ws._readyState === CLOSED) return;
    ws.dispatchEvent(new Event('error'));
    finish(ws, 1006, '', false);
  }

  globalThis.__websocketOpen = function(id, protocol, extensions) {
    var ws = live(id);
    if (!ws || ws._readyState !== CONNECTING) return;
    ws._protocol = protocol || '';
    ws._extensions = extensions || '';
    ws._readyState = OPEN;
    ws.dispatchEvent(new Event('open'));
  };
  globalThis.__websocketMessageText = function(id, text) {
    var ws = live(id);
    if (!ws || ws._readyState !== OPEN) return;
    ws.dispatchEvent(new MessageEvent('message', { data: text, origin: ws._origin }));
  };
  globalThis.__websocketMessageBinary = function(id, arr) {
    var ws = live(id);
    if (!ws || ws._readyState !== OPEN) return;
    var wire = [];
    for (var i = 0; i < arr.length; i++) wire[i] = arr.charCodeAt(i) & 255;
    var bytes = FormOps.bytes(wire);
    var data = ws._binaryType === 'arraybuffer' ? bytes.buffer : FormOps.makeBlob(bytes, '');
    ws.dispatchEvent(new MessageEvent('message', { data: data, origin: ws._origin }));
  };
  globalThis.__websocketFlushed = function(id, n) {
    var ws = sockets[id];
    if (!ws) return;
    ws._buffered -= n;
    if (ws._buffered < 0) ws._buffered = 0;
  };
  globalThis.__websocketError = function(id) {
    var ws = live(id);
    if (ws) fail(ws);
  };
  globalThis.__websocketClose = function(id, code, reason, clean) {
    var ws = live(id);
    if (!ws) return;
    if (clean !== 'true') { fail(ws); return; }
    finish(ws, code, reason || '', true);
  };
  globalThis.__websocketPending = function() {
    var n = 0;
    for (var k in sockets) if (sockets[k]._readyState !== CLOSED) n++;
    return n;
  };
  globalThis.__websocketFailAll = function() {
    for (var k in sockets) {
      var ws = sockets[k];
      if (ws) fail(ws);
    }
  };

  defineGlobal('WebSocket', WebSocket, 1);
})();
"#;
