(function() {
  'use strict';
  var apply = Reflect.apply;
  var toNumber = Number;
  var push = Array.prototype.push;
  var slice = Array.prototype.slice;
  var splice = Array.prototype.splice;
  var readTime = globalThis.__timerTime;
  delete globalThis.__timerTime;
  var runSource = globalThis.eval;
  var ownerGlobal = globalThis;
  var state = globalThis.__agentTimers;
  var timers = state.timers;
  var realm = globalThis.__realmId || 0;

  function current(reached) { return toNumber(readTime(reached)); }
  function clamped(delay, level) { return level > 5 && delay < 4 ? 4 : delay; }
  function schedule(name, args, repeat) {
    if (args.length === 0) throw new TypeError(name + ': 1 argument required, but only 0 present');
    var handler = args[0];
    if (typeof handler !== 'function') {
      var source = `${handler}`;
      handler = function() { runSource(source); };
    }
    var delay = args[1] | 0;
    if (delay < 0) delay = 0;
    var level = state.timerLevel;
    var id = state.nextId++;
    apply(push, timers, [{
      id: id, cb: handler, args: apply(slice, args, [2]), global: ownerGlobal, delay: delay,
      at: current() + clamped(delay, level), level: level + 1, seq: id, realm: realm, repeat: repeat
    }]);
    return id;
  }
  function remove(id) {
    for (var i = 0; i < timers.length; i++) {
      if (timers[i].id === id && timers[i].realm === realm) { apply(splice, timers, [i, 1]); return; }
    }
  }
  function cancel(id) { remove(id | 0); }
  function queueTask(cb, delay) {
    var id = {};
    delay = delay || 0;
    apply(push, timers, [{
      id: id, cb: cb, args: [], global: ownerGlobal, delay: delay,
      at: current() + delay, level: 0, seq: state.nextId++, realm: realm, repeat: false
    }]);
    return id;
  }
  globalThis.setTimeout = function setTimeout(handler) { return schedule('setTimeout', arguments, false); };
  globalThis.setInterval = function setInterval(handler) { return schedule('setInterval', arguments, true); };
  globalThis.clearTimeout = function clearTimeout() { cancel(arguments[0]); };
  globalThis.clearInterval = function clearInterval() { cancel(arguments[0]); };
  Object.defineProperty(globalThis, '__queueTask', { configurable: true, value: queueTask });
  Object.defineProperty(globalThis, '__cancelTask', { configurable: true, value: remove });

  globalThis.__runTimers = function(budget, nowMs) {
    budget = toNumber(budget);
    var realtime = nowMs !== undefined;
    var now = realtime ? current(nowMs) : 0;
    var fired = 0;
    while (fired < budget) {
      var pending = globalThis.__pending;
      if (!realtime && ((pending && Object.keys(pending).length > 0) || state.rawInFlight > 0)) break;
      var idx = -1, bestKey = 0, bestSeq = 0;
      for (var i = 0; i < timers.length; i++) {
        var t = timers[i];
        if (realtime && t.at > now) continue;
        var key = realtime ? t.at : t.delay;
        if (idx < 0 || key < bestKey || (key === bestKey && t.seq < bestSeq)) { idx = i; bestKey = key; bestSeq = t.seq; }
      }
      if (idx < 0) break;
      var due = apply(splice, timers, [idx, 1])[0];
      now = current(due.at);
      fired++;
      var level = due.level;
      if (due.repeat) {
        due.at = now + clamped(due.delay, level);
        due.level = level + 1;
        due.seq = state.nextId++;
        apply(push, timers, [due]);
      }
      if (typeof globalThis.__traceProtocol === 'function') globalThis.__traceProtocol('timer_realm', 'performed', 'realm=' + due.realm + ';sequence=' + due.seq);
      var reportTimerException = state.taskHooks[due.realm].__reportTaskException;
      state.timerLevel = level;
      try { apply(due.cb, due.global, due.args); }
      catch (ex) { reportTimerException(ex); }
      finally { state.timerLevel = 0; }
      var p = globalThis.__pending;
      if ((p && Object.keys(p).length > 0) || state.rawInFlight > 0) break;
      now = current();
    }
    return fired;
  };
  globalThis.__nextTimerDelay = function() {
    var best = -1, now = current();
    for (var i = 0; i < timers.length; i++) {
      var d = timers[i].at - now; if (d < 0) d = 0;
      if (best < 0 || d < best) best = d;
    }
    return best;
  };
})();
