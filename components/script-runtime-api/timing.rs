use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};

use script_engine_api::{CallCx, NativeFn, ScriptEngine};

use crate::HostState;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeResolution {
    pub default_ms: f64,
    pub isolated_ms: f64,
}

impl TimeResolution {
    pub const SPEC: Self = Self {
        default_ms: 0.1,
        isolated_ms: 0.005,
    };

    fn clamped(self) -> Self {
        Self {
            default_ms: self.default_ms.max(Self::SPEC.default_ms),
            isolated_ms: self.isolated_ms.max(Self::SPEC.isolated_ms),
        }
    }
}

impl Default for TimeResolution {
    fn default() -> Self {
        Self::SPEC
    }
}

type Reader = Arc<dyn Fn() -> f64 + Send + Sync>;

struct ClockState {
    read: Reader,
    epoch_offset_ms: f64,
    skipped_ms: Mutex<f64>,
    skips: bool,
    resolution: TimeResolution,
}

#[derive(Clone)]
pub struct SharedClock(Arc<ClockState>);

impl SharedClock {
    pub fn process() -> Self {
        static PROCESS: OnceLock<SharedClock> = OnceLock::new();
        PROCESS
            .get_or_init(|| Self::anchored(Arc::new(system_monotonic_ms), 0.0, false))
            .clone()
    }

    pub fn skipping() -> Self {
        Self::anchored(Arc::new(system_monotonic_ms), 0.0, true)
    }

    pub fn from_reader(epoch_ms_at_zero: f64, reader: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self(Arc::new(ClockState {
            read: Arc::new(reader),
            epoch_offset_ms: epoch_ms_at_zero,
            skipped_ms: Mutex::new(0.0),
            skips: true,
            resolution: TimeResolution::SPEC,
        }))
    }

    pub fn from_anchor(epoch_offset_ms: f64, skipped_ms: f64) -> Self {
        Self(Arc::new(ClockState {
            read: Arc::new(system_monotonic_ms),
            epoch_offset_ms,
            skipped_ms: Mutex::new(skipped_ms),
            skips: false,
            resolution: TimeResolution::SPEC,
        }))
    }

    fn anchored(read: Reader, skipped_ms: f64, skips: bool) -> Self {
        let mono = read();
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1_000.0)
            .unwrap_or(0.0);
        Self(Arc::new(ClockState {
            read,
            epoch_offset_ms: wall - mono,
            skipped_ms: Mutex::new(skipped_ms),
            skips,
            resolution: TimeResolution::SPEC,
        }))
    }

    pub fn with_resolution(&self, resolution: TimeResolution) -> Self {
        let state = &self.0;
        Self(Arc::new(ClockState {
            read: state.read.clone(),
            epoch_offset_ms: state.epoch_offset_ms,
            skipped_ms: Mutex::new(self.skipped()),
            skips: state.skips,
            resolution: resolution.clamped(),
        }))
    }

    pub fn now_ms(&self) -> f64 {
        (self.0.read)() + self.skipped()
    }

    pub fn epoch_now_ms(&self) -> f64 {
        self.now_ms() + self.0.epoch_offset_ms
    }

    pub fn skip(&self, ms: f64) {
        if self.0.skips && ms > 0.0 {
            *self.0.skipped_ms.lock().expect("clock skip") += ms;
        }
    }

    pub fn skip_to(&self, moment_ms: f64) {
        self.skip(moment_ms - self.now_ms());
    }

    pub fn skips(&self) -> bool {
        self.0.skips
    }

    pub fn anchor(&self) -> (f64, f64) {
        (self.0.epoch_offset_ms, self.skipped())
    }

    pub fn resolution(&self) -> TimeResolution {
        self.0.resolution
    }

    pub fn coarsen(&self, moment_ms: f64, isolated: bool) -> f64 {
        let step_us = if isolated {
            self.0.resolution.isolated_ms
        } else {
            self.0.resolution.default_ms
        } * 1_000.0;
        let ticks = (moment_ms * 1_000.0 / step_us + 1e-9).floor();
        ticks * step_us / 1_000.0
    }

    pub fn coarsen_epoch(&self, moment_ms: f64, isolated: bool) -> f64 {
        self.coarsen(moment_ms + self.0.epoch_offset_ms, isolated)
    }

    fn skipped(&self) -> f64 {
        *self.0.skipped_ms.lock().expect("clock skip")
    }
}

impl Default for SharedClock {
    fn default() -> Self {
        Self::process()
    }
}

#[cfg(windows)]
fn system_monotonic_ms() -> f64 {
    use windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTimePrecise;
    let mut ticks = 0u64;
    unsafe { QueryUnbiasedInterruptTimePrecise(&mut ticks) };
    ticks as f64 / 10_000.0
}

#[cfg(all(unix, not(target_vendor = "apple")))]
fn system_monotonic_ms() -> f64 {
    clock_ms(libc::CLOCK_MONOTONIC)
}

#[cfg(target_vendor = "apple")]
fn system_monotonic_ms() -> f64 {
    clock_ms(libc::CLOCK_UPTIME_RAW)
}

#[cfg(unix)]
fn clock_ms(id: libc::clockid_t) -> f64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(id, &mut ts) };
    ts.tv_sec as f64 * 1_000.0 + ts.tv_nsec as f64 / 1_000_000.0
}

#[cfg(not(any(windows, unix)))]
fn system_monotonic_ms() -> f64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1_000.0
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TimerTime {
    base_ms: f64,
    now_ms: f64,
    held: bool,
}

impl TimerTime {
    pub(crate) fn starting(clock: &SharedClock) -> Self {
        Self::default().continued(clock)
    }

    pub(crate) fn continued(self, clock: &SharedClock) -> Self {
        Self {
            base_ms: clock.now_ms() - self.now_ms,
            ..self
        }
    }

    pub(crate) fn elapsed_ms(&self, clock: &SharedClock) -> f64 {
        clock.now_ms() - self.base_ms
    }

    pub(crate) fn read(&mut self, clock: &SharedClock, reached_ms: f64) -> f64 {
        if !self.held {
            self.now_ms = self.now_ms.max(self.elapsed_ms(clock));
        }
        if reached_ms.is_finite() {
            self.now_ms = self.now_ms.max(reached_ms);
        }
        self.now_ms
    }

    pub(crate) fn hold(&mut self) {
        self.held = true;
    }

    pub(crate) fn resume(&mut self, clock: &SharedClock) {
        *self = self.continued(clock);
        self.held = false;
    }
}

fn with_agent<E: ScriptEngine, T>(
    cx: &E::CallCx<'_>,
    read: impl FnOnce(&mut crate::AgentState) -> T,
) -> Option<T> {
    let data = cx.host_data()?;
    let host = data.downcast_ref::<RefCell<HostState>>()?;
    let agent = host.borrow().agent.upgrade()?;
    let result = read(&mut agent.borrow_mut());
    Some(result)
}

fn clock_from_call<E: ScriptEngine>(cx: &E::CallCx<'_>) -> Option<SharedClock> {
    with_agent::<E, _>(cx, |agent| agent.clock.clone())
}

fn isolated_arg<E: ScriptEngine>(cx: &mut E::CallCx<'_>) -> Result<bool, E::Error> {
    let value = cx.arg(0);
    Ok(cx.value_to_string(&value)? == "true")
}

struct HrNow;
impl<E: ScriptEngine> NativeFn<E> for HrNow {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let isolated = isolated_arg::<E>(cx)?;
        let now = clock_from_call::<E>(cx).map_or(0.0, |c| c.coarsen(c.now_ms(), isolated));
        cx.make_string(&now.to_string())
    }
}

struct HrMoment;
impl<E: ScriptEngine> NativeFn<E> for HrMoment {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let now = clock_from_call::<E>(cx).map_or(0.0, |c| c.now_ms());
        cx.make_string(&now.to_string())
    }
}

struct HrEpoch;
impl<E: ScriptEngine> NativeFn<E> for HrEpoch {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let isolated = isolated_arg::<E>(cx)?;
        let moment = cx.arg(1);
        let moment = cx.value_to_number(&moment)?;
        let epoch = clock_from_call::<E>(cx).map_or(0.0, |c| c.coarsen_epoch(moment, isolated));
        cx.make_string(&epoch.to_string())
    }
}

struct HrAt;
impl<E: ScriptEngine> NativeFn<E> for HrAt {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let isolated = isolated_arg::<E>(cx)?;
        let moment = cx.arg(1);
        let moment = cx.value_to_number(&moment)?;
        let moment = clock_from_call::<E>(cx).map_or(0.0, |c| c.coarsen(moment, isolated));
        cx.make_string(&moment.to_string())
    }
}

struct ReadTimerTime;
impl<E: ScriptEngine> NativeFn<E> for ReadTimerTime {
    fn call(cx: &mut E::CallCx<'_>) -> Result<E::Value, E::Error> {
        let reached = cx.arg(0);
        let reached = cx.value_to_number(&reached)?;
        let now = with_agent::<E, _>(cx, |agent| agent.timer_time.read(&agent.clock, reached));
        cx.make_string(&now.unwrap_or(0.0).to_string())
    }
}

pub(crate) fn install_clock<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.set_function::<HrNow>("__hrNow", 1)?;
    engine.set_function::<HrMoment>("__hrMoment", 0)?;
    engine.set_function::<HrEpoch>("__hrEpoch", 2)?;
    engine.set_function::<HrAt>("__hrAt", 2)?;
    engine.set_function::<ReadTimerTime>("__timerTime", 1)?;
    engine.eval(CLOCK_BOOTSTRAP)?;
    Ok(())
}

pub(crate) fn install_timing_surface<E: ScriptEngine>(
    engine: &mut crate::Surface<'_, '_, E>,
    is_window: bool,
) -> Result<(), crate::SurfaceError<E::Error>> {
    engine.eval(
        &TIMING_BOOTSTRAP.replace("__IS_WINDOW__", if is_window { "true" } else { "false" }),
    )?;
    Ok(())
}

const CLOCK_BOOTSTRAP: &str = r#"
(function() {
  if (!('crossOriginIsolated' in globalThis)) {
    Object.defineProperty(globalThis, 'crossOriginIsolated', {
      configurable: true, enumerable: true, get: function() { return false; }
    });
  }
  var readHrNow = __hrNow;
  var readHrEpoch = __hrEpoch;
  var readHrAt = __hrAt;
  var origin = Number(__hrMoment()), timerOrigin = Number(__timerTime(0));
  delete globalThis.__hrNow;
  delete globalThis.__hrMoment;
  delete globalThis.__hrEpoch;
  delete globalThis.__hrAt;
  var isolated = globalThis.crossOriginIsolated === true;
  var timeOrigin = Number(readHrEpoch(isolated, origin));
  var finite = Number.isFinite;
  var lastNow = 0;
  function now() {
    var elapsed = readHrNow(isolated) - origin;
    if (finite(elapsed) && elapsed > lastNow) lastNow = elapsed;
    return lastNow;
  }
  function at(agentMs) {
    var elapsed = readHrAt(isolated, origin + (agentMs - timerOrigin)) - origin;
    return finite(elapsed) && elapsed > 0 ? elapsed : 0;
  }
  globalThis.__realmClock = { now: now, at: at, timeOrigin: timeOrigin };
})();
"#;

const TIMING_BOOTSTRAP: &str = r#"
(function() {
  var isWindow = __IS_WINDOW__;
  var now = globalThis.__realmClock.now, timeOrigin = globalThis.__realmClock.timeOrigin;
  delete globalThis.__realmClock;
  var schedulePerformanceTask = globalThis.__queueTask;
  var reportPerformanceException = globalThis.__reportListenerException;

  function defineTag(ctor, name) {
    if (typeof Symbol !== 'undefined' && Symbol.toStringTag) {
      ctor.prototype[Symbol.toStringTag] = name;
    }
  }

  function PerformanceEntry(name, entryType, startTime, duration) {
    this.name = String(name);
    this.entryType = entryType;
    this.startTime = startTime;
    this.duration = duration;
  }
  PerformanceEntry.prototype.toJSON = function() {
    return { name: this.name, entryType: this.entryType,
             startTime: this.startTime, duration: this.duration };
  };
  defineTag(PerformanceEntry, 'PerformanceEntry');
  globalThis.PerformanceEntry = PerformanceEntry;
  if (typeof globalThis.__sc_registerUncloneable === 'function') {
    globalThis.__sc_registerUncloneable(PerformanceEntry, 'PerformanceEntry');
  }

  function PerformanceMark(name, options) {
    name = String(name);
    if (isWindow && markNameIsReserved(name)) {
      throw new DOMException("'" + name + "' is a navigation timing attribute.", "SyntaxError");
    }
    var startTime = now();
    var detail = null;
    if (options !== undefined && options !== null) {
      if (options.startTime !== undefined) {
        startTime = Number(options.startTime);
        if (!(startTime >= 0)) throw new TypeError("mark startTime must be non-negative");
      }
      if (options.detail !== undefined && options.detail !== null) {
        detail = globalThis.__structuredClone(options.detail);
      }
    }
    PerformanceEntry.call(this, name, 'mark', startTime, 0);
    this.detail = detail;
  }
  PerformanceMark.prototype = Object.create(PerformanceEntry.prototype);
  PerformanceMark.prototype.constructor = PerformanceMark;
  PerformanceMark.prototype.toJSON = function() {
    var j = PerformanceEntry.prototype.toJSON.call(this);
    j.detail = this.detail;
    return j;
  };
  defineTag(PerformanceMark, 'PerformanceMark');
  globalThis.PerformanceMark = PerformanceMark;

  function PerformanceMeasure(name, startTime, duration, detail) {
    PerformanceEntry.call(this, name, 'measure', startTime, duration);
    this.detail = detail === undefined ? null : detail;
  }
  PerformanceMeasure.prototype = Object.create(PerformanceEntry.prototype);
  PerformanceMeasure.prototype.constructor = PerformanceMeasure;
  PerformanceMeasure.prototype.toJSON = function() {
    var j = PerformanceEntry.prototype.toJSON.call(this);
    j.detail = this.detail;
    return j;
  };
  defineTag(PerformanceMeasure, 'PerformanceMeasure');
  globalThis.PerformanceMeasure = PerformanceMeasure;

  var entries = [];
  var observers = [];
  var deliveryScheduled = false;

  function sortedCopy(list) {
    var out = list.slice();
    out.sort(function(a, b) { return a.startTime - b.startTime; });
    return out;
  }

  function scheduleDelivery() {
    if (deliveryScheduled) return;
    deliveryScheduled = true;
    schedulePerformanceTask(function() {
      deliveryScheduled = false;
      var snapshot = observers.slice();
      for (var i = 0; i < snapshot.length; i++) {
        var o = snapshot[i];
        if (o._buffer.length === 0) continue;
        var records = o._buffer;
        o._buffer = [];
        var dropped = o._dropped; o._dropped = 0;
        try { o._callback.call(o, new PerformanceObserverEntryList(records), o, { droppedEntriesCount: dropped }); }
        catch (ex) { reportPerformanceException(ex); }
      }
    });
  }

  function addEntry(entry) {
    entries.push(entry);
    for (var i = 0; i < observers.length; i++) {
      if (observers[i]._types[entry.entryType]) observers[i]._buffer.push(entry);
    }
    scheduleDelivery();
    return entry;
  }

  function filterEntries(list, name, type) {
    var out = [];
    for (var i = 0; i < list.length; i++) {
      var e = list[i];
      if (name !== undefined && e.name !== name) continue;
      if (type !== undefined && type !== null && e.entryType !== type) continue;
      out.push(e);
    }
    return out;
  }

  function PerformanceObserverEntryList(list) { this._l = sortedCopy(list); }
  PerformanceObserverEntryList.prototype.getEntries = function() { return this._l.slice(); };
  PerformanceObserverEntryList.prototype.getEntriesByType = function(type) {
    return filterEntries(this._l, undefined, String(type));
  };
  PerformanceObserverEntryList.prototype.getEntriesByName = function(name, type) {
    return filterEntries(this._l, String(name), type === undefined ? undefined : String(type));
  };
  defineTag(PerformanceObserverEntryList, 'PerformanceObserverEntryList');
  globalThis.PerformanceObserverEntryList = PerformanceObserverEntryList;

  var SUPPORTED = ['mark', 'measure'];
  function PerformanceObserver(callback) {
    if (typeof callback !== 'function') {
      throw new TypeError("PerformanceObserver requires a callback");
    }
    this._callback = callback;
    this._buffer = [];
    this._types = {};
    this._dropped = 0;
    this._mode = null;
  }
  PerformanceObserver.prototype.observe = function(options) {
    options = options || {};
    var hasList = options.entryTypes !== undefined;
    var hasType = options.type !== undefined;
    if (hasList && hasType) {
      throw new TypeError("observe(): entryTypes and type are mutually exclusive");
    }
    if (!hasList && !hasType) {
      throw new TypeError("observe(): either entryTypes or type is required");
    }
    if (hasList && this._mode === 'type') {
      throw new DOMException("This observer has performed observe({type}).", "InvalidModificationError");
    }
    if (hasType && this._mode === 'entryTypes') {
      throw new DOMException("This observer has performed observe({entryTypes}).", "InvalidModificationError");
    }
    if (hasList) {
      this._mode = 'entryTypes';
      this._types = {};
      var list = options.entryTypes;
      if (typeof list !== 'object' || typeof list.length !== 'number') {
        throw new TypeError("observe(): entryTypes is not a sequence");
      }
      var any = false;
      for (var i = 0; i < list.length; i++) {
        if (SUPPORTED.indexOf(String(list[i])) !== -1) { this._types[String(list[i])] = true; any = true; }
      }
      if (!any) { unregister(this); return; }
    } else {
      this._mode = 'type';
      var type = String(options.type);
      if (SUPPORTED.indexOf(type) === -1) return;
      this._types[type] = true;
      if (options.buffered) {
        var buffered = filterEntries(entries, undefined, type);
        for (var j = 0; j < buffered.length; j++) this._buffer.push(buffered[j]);
        if (buffered.length) scheduleDelivery();
      }
    }
    if (observers.indexOf(this) === -1) observers.push(this);
  };
  function unregister(o) {
    var i = observers.indexOf(o);
    if (i !== -1) observers.splice(i, 1);
  }
  PerformanceObserver.prototype.disconnect = function() {
    unregister(this);
    this._buffer = [];
    this._types = {};
    this._mode = null;
  };
  PerformanceObserver.prototype.takeRecords = function() {
    var out = sortedCopy(this._buffer);
    this._buffer = [];
    return out;
  };
  var SUPPORTED_FROZEN = Object.freeze(SUPPORTED.slice());
  Object.defineProperty(PerformanceObserver, 'supportedEntryTypes', {
    configurable: true,
    get: function() { return SUPPORTED_FROZEN; }
  });
  defineTag(PerformanceObserver, 'PerformanceObserver');
  globalThis.PerformanceObserver = PerformanceObserver;

  var TIMING_KEYS = ['navigationStart', 'unloadEventStart', 'unloadEventEnd', 'redirectStart',
    'redirectEnd', 'fetchStart', 'domainLookupStart', 'domainLookupEnd', 'connectStart',
    'connectEnd', 'secureConnectionStart', 'requestStart', 'responseStart', 'responseEnd',
    'domLoading', 'domInteractive', 'domContentLoadedEventStart', 'domContentLoadedEventEnd',
    'domComplete', 'loadEventStart', 'loadEventEnd'];
  function PerformanceTiming() {
    for (var i = 0; i < TIMING_KEYS.length; i++) { this[TIMING_KEYS[i]] = 0; }
    this.navigationStart = Math.floor(timeOrigin);
  }
  PerformanceTiming.prototype.toJSON = function() {
    var j = {};
    for (var i = 0; i < TIMING_KEYS.length; i++) { j[TIMING_KEYS[i]] = this[TIMING_KEYS[i]]; }
    return j;
  };
  defineTag(PerformanceTiming, 'PerformanceTiming');
  globalThis.PerformanceTiming = PerformanceTiming;

  function PerformanceNavigation() { this.type = 0; this.redirectCount = 0; }
  PerformanceNavigation.prototype.TYPE_NAVIGATE = PerformanceNavigation.TYPE_NAVIGATE = 0;
  PerformanceNavigation.prototype.TYPE_RELOAD = PerformanceNavigation.TYPE_RELOAD = 1;
  PerformanceNavigation.prototype.TYPE_BACK_FORWARD = PerformanceNavigation.TYPE_BACK_FORWARD = 2;
  PerformanceNavigation.prototype.TYPE_RESERVED = PerformanceNavigation.TYPE_RESERVED = 255;
  PerformanceNavigation.prototype.toJSON = function() {
    return { type: this.type, redirectCount: this.redirectCount };
  };
  defineTag(PerformanceNavigation, 'PerformanceNavigation');
  globalThis.PerformanceNavigation = PerformanceNavigation;

  var timing = new PerformanceTiming();
  var navigation = new PerformanceNavigation();

  function markNameIsReserved(name) {
    return TIMING_KEYS.indexOf(name) !== -1;
  }
  function convertMarkToTimestamp(mark) {
    if (typeof mark === 'string') {
      if (markNameIsReserved(mark)) {
        if (!isWindow) throw new TypeError("Navigation timing names require a Window");
        if (mark === 'navigationStart') return 0;
        var value = timing[mark];
        if (value === 0) {
          throw new DOMException("'" + mark + "' has a value of zero.", "InvalidAccessError");
        }
        return value - timing.navigationStart;
      }
      var found = filterEntries(entries, mark, 'mark');
      if (found.length === 0) {
        throw new DOMException("The mark '" + mark + "' does not exist.", "SyntaxError");
      }
      return found[found.length - 1].startTime;
    }
    var n = Number(mark);
    if (!(n >= 0)) throw new TypeError("A timestamp must be non-negative");
    return n;
  }

  function Performance() { EventTarget.call(this); }
  Performance.prototype = Object.create(EventTarget.prototype);
  Performance.prototype.constructor = Performance;
  Performance.prototype.now = function() { return now(); };
  Object.defineProperty(Performance.prototype, 'timeOrigin', {
    configurable: true, enumerable: true, get: function() { return timeOrigin; }
  });
  Object.defineProperty(Performance.prototype, 'timing', {
    configurable: true, enumerable: true, get: function() { return timing; }
  });
  Object.defineProperty(Performance.prototype, 'navigation', {
    configurable: true, enumerable: true, get: function() { return navigation; }
  });
  Performance.prototype.toJSON = function() {
    return { timeOrigin: timeOrigin, timing: timing.toJSON(), navigation: navigation.toJSON() };
  };
  Performance.prototype.getEntries = function() { return sortedCopy(entries); };
  Performance.prototype.getEntriesByType = function(type) {
    return filterEntries(sortedCopy(entries), undefined, String(type));
  };
  Performance.prototype.getEntriesByName = function(name, type) {
    return filterEntries(sortedCopy(entries), String(name), type === undefined || type === null ? undefined : String(type));
  };
  Performance.prototype.mark = function(name, options) {
    if (arguments.length === 0) throw new TypeError("mark requires a name");
    name = String(name);
    return addEntry(new PerformanceMark(name, options));
  };
  Performance.prototype.measure = function(name, startOrOptions, endMark) {
    if (arguments.length === 0) throw new TypeError("measure requires a name");
    name = String(name);
    var start, end, detail = null;
    var isDict = startOrOptions !== null && typeof startOrOptions === 'object';
    if (isDict) {
      if (endMark !== undefined) {
        throw new TypeError("measure(): endMark cannot accompany a measure-options dictionary");
      }
      var hasStart = startOrOptions.start !== undefined;
      var hasEnd = startOrOptions.end !== undefined;
      var hasDur = startOrOptions.duration !== undefined;
      if (hasDur && !(hasStart || hasEnd)) {
        throw new TypeError("measure(): duration needs a start or an end");
      }
      if (hasStart && hasEnd && hasDur) {
        throw new TypeError("measure(): start, end and duration are over-determined");
      }
      if (startOrOptions.detail !== undefined && startOrOptions.detail !== null) {
        detail = globalThis.__structuredClone(startOrOptions.detail);
      }
      if (hasStart) start = convertMarkToTimestamp(startOrOptions.start);
      if (hasEnd) end = convertMarkToTimestamp(startOrOptions.end);
      if (hasDur) {
        var d = convertMarkToTimestamp(startOrOptions.duration);
        if (start === undefined) start = end - d; else end = start + d;
      }
      if (start === undefined) start = 0;
      if (end === undefined) end = now();
    } else {
      start = (startOrOptions === undefined) ? 0 : convertMarkToTimestamp(startOrOptions);
      end = (endMark === undefined) ? now() : convertMarkToTimestamp(endMark);
    }
    return addEntry(new PerformanceMeasure(name, start, end - start, detail));
  };
  Performance.prototype.clearMarks = function(name) {
    entries = filterOut(entries, 'mark', name);
  };
  Performance.prototype.clearMeasures = function(name) {
    entries = filterOut(entries, 'measure', name);
  };
  function filterOut(list, type, name) {
    var out = [];
    for (var i = 0; i < list.length; i++) {
      var e = list[i];
      if (e.entryType === type && (name === undefined || e.name === String(name))) continue;
      out.push(e);
    }
    return out;
  }
  Performance.prototype.clearResourceTimings = function() {};
  Performance.prototype.setResourceTimingBufferSize = function() {};
  defineTag(Performance, 'Performance');
  globalThis.Performance = Performance;
  globalThis.performance = new Performance();
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarsening_floors_to_the_spec_grid() {
        let clock = SharedClock::from_reader(0.0, || 0.0);
        assert_eq!(clock.coarsen(12.5, false), 12.5);
        assert_eq!(clock.coarsen(12.5999, false), 12.5);
        assert_eq!(clock.coarsen(12.5049, true), 12.5);
        assert_eq!(clock.coarsen(12.5051, true), 12.505);
    }

    #[test]
    fn host_resolution_never_goes_below_the_spec() {
        let clock = SharedClock::from_reader(0.0, || 0.0).with_resolution(TimeResolution {
            default_ms: 0.001,
            isolated_ms: 0.0001,
        });
        assert_eq!(clock.resolution(), TimeResolution::SPEC);
    }

    #[test]
    fn only_a_skipping_clock_skips() {
        let harness = SharedClock::from_reader(0.0, || 10.0);
        harness.skip_to(25.0);
        assert_eq!(harness.now_ms(), 25.0);
        let product = SharedClock::process();
        let before = product.now_ms();
        product.skip(60_000.0);
        assert!(product.now_ms() - before < 60_000.0);
    }

    #[test]
    fn the_system_source_is_monotonic_and_anchored_to_the_epoch() {
        let clock = SharedClock::process();
        let a = clock.now_ms();
        let b = clock.now_ms();
        assert!(b >= a);
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
            * 1_000.0;
        assert!((clock.epoch_now_ms() - wall).abs() < 1_000.0);
        let (offset, skipped) = clock.anchor();
        let child = SharedClock::from_anchor(offset, skipped);
        assert!((child.epoch_now_ms() - clock.epoch_now_ms()).abs() < 50.0);
    }
}
